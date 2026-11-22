use super::*;

pub(super) const MAX_WINDOW_DAYS: u32 = 366;
const DAY_MS: u64 = 86_400_000;
const MAX_UTC_OFFSET_MS: u64 = 14 * 3_600_000;

#[receive(
    contract = "marketplace",
    name = "setDayAvailability",
    parameter = "DayAvailability",
    error = "ContractError",
    mutable,
    enable_logger
)]
fn set_day_availability(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), ContractError> {
    let specialist = sender(ctx)?;
    let input: DayAvailability = parameter(ctx.parameter_cursor())?;
    let key = DayKey {
        specialist,
        day: input.day,
    };
    // The caller supplies the UTC boundaries of this local civil date.
    // The date ordinal constrains them even when adjacent dates are unpublished.
    let nominal_start = u64::from(input.day) * DAY_MS;
    let nominal_end = nominal_start + DAY_MS;
    ensure!(
        input.starts_at.timestamp_millis().abs_diff(nominal_start) <= MAX_UTC_OFFSET_MS
            && input.ends_at.timestamp_millis().abs_diff(nominal_end) <= MAX_UTC_OFFSET_MS
            && input.starts_at < input.ends_at
            && ctx.metadata().slot_time() < input.ends_at,
        ContractError::InvalidCalendar
    );
    let days = &mut host.state_mut().days;
    let reserved_minutes = if let Some(current) = days.get(&key) {
        ensure!(
            input.starts_at == current.starts_at && input.ends_at == current.ends_at,
            ContractError::InvalidCalendar
        );
        current.reserved_minutes
    } else {
        // A 28-hour swing in UTC offset can also overlap dates two ordinals apart.
        // More distant dates cannot overlap under the bounds above.
        for distance in 1..=2 {
            if let Some(previous) = key
                .day
                .checked_sub(distance)
                .and_then(|day| days.get(&DayKey { specialist, day }))
            {
                ensure!(
                    if distance == 1 {
                        previous.ends_at == input.starts_at
                    } else {
                        previous.ends_at <= input.starts_at
                    },
                    ContractError::InvalidCalendar
                );
            }
            if let Some(next) = key
                .day
                .checked_add(distance)
                .and_then(|day| days.get(&DayKey { specialist, day }))
            {
                ensure!(
                    if distance == 1 {
                        input.ends_at == next.starts_at
                    } else {
                        input.ends_at <= next.starts_at
                    },
                    ContractError::InvalidCalendar
                );
            }
        }
        0
    };
    let _ = days.insert(
        key,
        DayCapacity {
            starts_at: input.starts_at,
            ends_at: input.ends_at,
            free_minutes: input.free_minutes,
            reserved_minutes,
        },
    );
    logger.log(&Event::DayAvailabilitySet {
        specialist,
        day: input.day,
        free_minutes: input.free_minutes,
    })?;
    Ok(())
}

/// Compute the complete allocation before modifying any capacity bucket.
pub(super) fn plan(
    state: &State,
    terms: &Terms,
    now: Timestamp,
    overtime: &[Overtime],
) -> Result<Vec<Allocation>, ContractError> {
    let specialist = terms.specialist;
    // An unpublished deadline day has zero ordinary capacity. Its local UTC
    // boundaries may be unknown even when earlier days can cover the work.
    let deadline_day = state.days.get(&DayKey {
        specialist,
        day: terms.last_day,
    });
    let valid_deadline = match deadline_day {
        Some(day) => day.starts_at < terms.deadline && terms.deadline <= day.ends_at,
        None => {
            let nominal = u64::from(terms.last_day) * DAY_MS;
            let deadline = terms.deadline.timestamp_millis();
            deadline > nominal.saturating_sub(MAX_UTC_OFFSET_MS)
                && deadline <= nominal + DAY_MS + MAX_UTC_OFFSET_MS
        }
    };
    ensure!(valid_deadline, ContractError::InvalidCalendar);
    ensure!(
        overtime.len() <= (terms.last_day - terms.first_day + 1) as usize
            && overtime.windows(2).all(|pair| pair[0].day < pair[1].day),
        ContractError::InvalidOvertime
    );
    let mut extras = overtime.iter().rev().peekable();
    let mut remaining = terms.minutes;
    let mut extra_total = 0u32;
    let mut allocated = Vec::new();
    for day in (terms.first_day..=terms.last_day).rev() {
        let extra = extras.next_if(|entry| entry.day == day);
        let capacity = state.days.get(&DayKey { specialist, day });
        let eligible =
            capacity.filter(|entry| entry.ends_at > now && entry.starts_at < terms.deadline);
        let ordinary_minutes = eligible
            .as_ref()
            .map_or(0, |entry| entry.free_minutes.min(remaining));
        remaining -= ordinary_minutes;
        let overtime_minutes = if let Some(extra) = extra {
            ensure!(
                eligible.is_some() && extra.minutes > 0,
                ContractError::InvalidOvertime
            );
            extra_total = extra_total
                .checked_add(extra.minutes)
                .ok_or(ContractError::InvalidOvertime)?;
            extra.minutes
        } else {
            0
        };
        if ordinary_minutes > 0 || overtime_minutes > 0 {
            allocated.push(Allocation {
                day,
                ordinary_minutes,
                overtime_minutes,
            });
        }
        if remaining == 0 && extras.peek().is_none() {
            break;
        }
    }
    ensure!(
        extras.next().is_none() && extra_total <= remaining,
        ContractError::InvalidOvertime
    );
    ensure!(
        extra_total == remaining,
        ContractError::InsufficientCapacity
    );
    Ok(allocated)
}
