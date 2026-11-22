use super::*;

pub(super) const MAX_WINDOW_DAYS: u32 = 366;
const DAY_MS: u64 = 86_400_000;
const MAX_UTC_OFFSET_MS: u64 = 14 * 3_600_000;

struct NeighborBoundary {
    distance: u32,
    time: Timestamp,
}

// With UTC offsets in ±14 hours, only dates one or two ordinals away can
// constrain an unpublished date. An immediate neighbor already constrains the
// more distant one, since all published consecutive days share a boundary.
fn neighboring_boundaries(
    days: &StateMap<DayKey, DayCapacity>,
    specialist: AccountAddress,
    day: u32,
) -> (Option<NeighborBoundary>, Option<NeighborBoundary>) {
    let previous = (1..=2).find_map(|distance| {
        let day = day.checked_sub(distance)?;
        let previous = days.get(&DayKey { specialist, day })?;
        Some(NeighborBoundary {
            distance,
            time: previous.ends_at,
        })
    });
    let next = (1..=2).find_map(|distance| {
        let day = day.checked_add(distance)?;
        let next = days.get(&DayKey { specialist, day })?;
        Some(NeighborBoundary {
            distance,
            time: next.starts_at,
        })
    });
    (previous, next)
}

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
        let (previous, next) = neighboring_boundaries(days, specialist, key.day);
        ensure!(
            previous.is_none_or(|end| if end.distance == 1 {
                end.time == input.starts_at
            } else {
                end.time <= input.starts_at
            }) && next.is_none_or(|start| if start.distance == 1 {
                input.ends_at == start.time
            } else {
                input.ends_at <= start.time
            }),
            ContractError::InvalidCalendar
        );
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

fn check_deadline(
    days: &StateMap<DayKey, DayCapacity>,
    terms: &Terms,
    deadline_day: Option<&DayCapacity>,
) -> Result<(), ContractError> {
    let deadline = terms.deadline;
    let valid = if let Some(date) = deadline_day {
        date.starts_at < deadline && deadline <= date.ends_at
    } else {
        let nominal = u64::from(terms.last_day) * DAY_MS;
        let (previous, next) = neighboring_boundaries(days, terms.specialist, terms.last_day);
        deadline.timestamp_millis() > nominal.saturating_sub(MAX_UTC_OFFSET_MS)
            && deadline.timestamp_millis() <= nominal + DAY_MS + MAX_UTC_OFFSET_MS
            && previous.is_none_or(|end| end.time < deadline)
            && next.is_none_or(|start| deadline <= start.time)
    };
    ensure!(valid, ContractError::InvalidCalendar);
    Ok(())
}

/// Submission only checks feasibility. Confirmation also collects the allocation
/// to reserve after the full plan passes.
pub(super) fn plan(
    state: &State,
    terms: &Terms,
    now: Timestamp,
    overtime: &[Overtime],
    mut on_allocation: impl FnMut(Allocation),
) -> Result<(), ContractError> {
    let specialist = terms.specialist;
    ensure!(
        overtime.len() <= (terms.last_day - terms.first_day + 1) as usize
            && overtime.windows(2).all(|pair| pair[0].day < pair[1].day),
        ContractError::InvalidOvertime
    );
    let mut extras = overtime.iter().rev().peekable();
    let mut remaining = terms.minutes;
    let mut extra_total = 0u32;
    for day in (terms.first_day..=terms.last_day).rev() {
        let extra = extras.next_if(|entry| entry.day == day);
        let capacity = state.days.get(&DayKey { specialist, day });
        if day == terms.last_day {
            check_deadline(&state.days, terms, capacity.as_deref())?;
        }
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
            on_allocation(Allocation {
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
    Ok(())
}

#[receive(
    contract = "marketplace",
    name = "viewDay",
    parameter = "DayKey",
    return_value = "Option<DayCapacity>",
    error = "ContractError"
)]
fn view_day(
    ctx: &ReceiveContext,
    host: &Host<State>,
) -> Result<Option<DayCapacity>, ContractError> {
    let mut key: DayKey = parameter(ctx.parameter_cursor())?;
    key.specialist = canonical(key.specialist);
    Ok(host.state().days.get(&key).map(|day| *day))
}
