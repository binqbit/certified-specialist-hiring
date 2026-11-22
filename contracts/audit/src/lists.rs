use super::*;

#[receive(
    contract = "auditor_registry",
    name = "publishList",
    parameter = "PublishList",
    error = "AuditError",
    mutable,
    enable_logger
)]
fn publish_list(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), AuditError> {
    let publisher = sender(ctx)?;
    let PublishList {
        id,
        revision,
        name,
        mut members,
    } = parameter(ctx.parameter_cursor())?;
    ensure!(
        !name.trim().is_empty()
            && name.len() <= MAX_LIST_NAME_BYTES
            && !members.is_empty()
            && members.len() <= MAX_LIST_MEMBERS,
        AuditError::InvalidList
    );
    let key = ListKey { publisher, id };
    let state = host.state_mut();
    ensure!(
        revision > state.latest_lists.get(&key).map_or(0, |r| *r),
        AuditError::InvalidRevision
    );

    for member in &mut members {
        *member = canonical(*member);
    }
    members.sort_unstable();
    ensure!(
        members.windows(2).all(|pair| pair[0] != pair[1]),
        AuditError::InvalidList
    );
    ensure!(
        members
            .iter()
            .all(|account| state.auditors.get(account).is_some()),
        AuditError::UnknownAuditor
    );
    let list = ListRef { key, revision };
    let _ = state.lists.insert(list, AuditorList { name, members });
    let _ = state.latest_lists.insert(key, revision);
    logger.log(&AuditEvent::ListPublished { list })?;
    Ok(())
}

#[receive(
    contract = "auditor_registry",
    name = "viewListRevision",
    parameter = "ListKey",
    return_value = "Option<u64>",
    error = "AuditError"
)]
fn view_list_revision(ctx: &ReceiveContext, host: &Host<State>) -> Result<Option<u64>, AuditError> {
    let mut key: ListKey = parameter(ctx.parameter_cursor())?;
    key.publisher = canonical(key.publisher);
    Ok(host
        .state()
        .latest_lists
        .get(&key)
        .map(|revision| *revision))
}

#[receive(
    contract = "auditor_registry",
    name = "viewList",
    parameter = "ListRef",
    return_value = "Option<AuditorList>",
    error = "AuditError"
)]
fn view_list(ctx: &ReceiveContext, host: &Host<State>) -> Result<Option<AuditorList>, AuditError> {
    let list = parameter::<ListRef>(ctx.parameter_cursor())?.canonical();
    Ok(host.state().lists.get(&list).map(|value| value.clone()))
}

#[receive(
    contract = "auditor_registry",
    name = "hasList",
    parameter = "ListRef",
    return_value = "bool",
    error = "AuditError"
)]
fn has_list(ctx: &ReceiveContext, host: &Host<State>) -> Result<bool, AuditError> {
    let list = parameter::<ListRef>(ctx.parameter_cursor())?.canonical();
    let state = host.state();
    let Some(latest) = state.latest_lists.get(&list.key) else {
        return Ok(false);
    };
    // The current revision was written atomically with its list. Older revisions can have gaps.
    Ok(list.revision == *latest || (list.revision < *latest && state.lists.get(&list).is_some()))
}
