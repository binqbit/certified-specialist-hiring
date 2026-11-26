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
    specialist: AccountAddress,
    last_day: u32,
    deadline: Timestamp,
    deadline_day: Option<&DayCapacity>,
) -> Result<(), ContractError> {
    let (previous, next) = if deadline_day.is_none() {
        neighboring_boundaries(days, specialist, last_day)
    } else {
        (None, None)
    };
    let valid = deadline_in_calendar(
        last_day,
        deadline,
        deadline_day,
        previous.map(|b| b.time),
        next.map(|b| b.time),
    );
    ensure!(valid, ContractError::InvalidCalendar);
    Ok(())
}

/// Check a deadline using the published date, or its nearest published boundaries
/// at most two ordinals away. Read-only clients of earlier modules use this same rule.
pub fn deadline_in_calendar(
    last_day: u32,
    deadline: Timestamp,
    published: Option<&DayCapacity>,
    previous_end: Option<Timestamp>,
    next_start: Option<Timestamp>,
) -> bool {
    if let Some(date) = published {
        date.starts_at < deadline && deadline <= date.ends_at
    } else {
        let nominal = u64::from(last_day) * DAY_MS;
        deadline.timestamp_millis() > nominal.saturating_sub(MAX_UTC_OFFSET_MS)
            && deadline.timestamp_millis() <= nominal + DAY_MS + MAX_UTC_OFFSET_MS
            && previous_end.is_none_or(|end| end < deadline)
            && next_start.is_none_or(|start| deadline <= start)
    }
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
            check_deadline(
                &state.days,
                specialist,
                day,
                terms.deadline,
                capacity.as_deref(),
            )?;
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

#[derive(Serialize, SchemaType)]
pub struct BookingCalendarQuery {
    pub specialist: AccountAddress,
    pub first_day: u32,
    pub last_day: u32,
}

#[derive(Serialize, SchemaType, Debug)]
pub struct BookingDay {
    pub capacity: Option<DayCapacity>,
    pub utc_deadline_valid: bool,
}

/// For an end-of-UTC-day deadline, the ±14-hour publication bound puts every
/// earlier date's end before the deadline and day + 2's start after it. Only
/// the following date can narrow an unpublished day's window.
pub fn utc_booking_day(
    day: u32,
    capacity: Option<DayCapacity>,
    next_day: Option<&DayCapacity>,
) -> BookingDay {
    const { assert!(MAX_UTC_OFFSET_MS < DAY_MS - 1) };
    let deadline = Timestamp::from_timestamp_millis((u64::from(day) + 1) * DAY_MS - 1);
    BookingDay {
        utc_deadline_valid: deadline_in_calendar(
            day,
            deadline,
            capacity.as_ref(),
            None,
            next_day.map(|next| next.starts_at),
        ),
        capacity,
    }
}

/// One bounded snapshot for the workspace's end-of-UTC-day deadlines. Missing
/// dates contribute zero hours. Their deadline bounds still depend on neighbours.
#[receive(
    contract = "marketplace",
    name = "viewBookingCalendar",
    parameter = "BookingCalendarQuery",
    return_value = "Vec<BookingDay>",
    error = "ContractError"
)]
fn view_booking_calendar(
    ctx: &ReceiveContext,
    host: &Host<State>,
) -> Result<Vec<BookingDay>, ContractError> {
    let query: BookingCalendarQuery = parameter(ctx.parameter_cursor())?;
    ensure!(
        query
            .last_day
            .checked_sub(query.first_day)
            .is_some_and(|n| n < MAX_WINDOW_DAYS),
        ContractError::InvalidCalendar
    );
    let specialist = canonical(query.specialist);
    let read_day = |day| {
        host.state()
            .days
            .get(&DayKey { specialist, day })
            .map(|entry| *entry)
    };
    let mut calendar = Vec::with_capacity((query.last_day - query.first_day + 1) as usize);
    let mut capacity = read_day(query.first_day);
    for day in query.first_day..=query.last_day {
        let next = if day < query.last_day || capacity.is_none() {
            day.checked_add(1).and_then(read_day)
        } else {
            None
        };
        calendar.push(utc_booking_day(day, capacity, next.as_ref()));
        capacity = next;
    }
    Ok(calendar)
}

/// Reserve an ordinary allocation after planning has checked every affected day.
pub(super) fn reserve(
    state: &mut State,
    specialist: AccountAddress,
    allocations: &[Allocation],
) -> Result<(), ContractError> {
    for allocation in allocations.iter().filter(|a| a.ordinary_minutes > 0) {
        let mut day = state
            .days
            .get_mut(&DayKey {
                specialist,
                day: allocation.day,
            })
            .ok_or(ContractError::InvalidCalendar)?;
        day.free_minutes -= allocation.ordinary_minutes;
        day.reserved_minutes = day
            .reserved_minutes
            .checked_add(u64::from(allocation.ordinary_minutes))
            .ok_or(ContractError::ArithmeticOverflow)?;
    }
    Ok(())
}
