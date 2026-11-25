//! Public self-declarations for discovery. Booking qualification is checked separately.
use crate::*;
use iri_string::types::IriStr;

const MAX_CLAIMS: usize = 16;
const MAX_LABEL_BYTES: usize = 160;
const MAX_URL_BYTES: usize = 2048;

#[derive(Serialize, SchemaType, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum QualificationClaim {
    Web3Id {
        qualification: Digest,
    },
    External {
        #[concordium(size_length = 1)]
        title: String,
        #[concordium(size_length = 1)]
        issuer: String,
        #[concordium(size_length = 2)]
        verification_url: String,
    },
}

#[derive(Serialize, SchemaType, Clone, Debug, PartialEq, Eq)]
pub struct QualificationProfile {
    pub revision: u64,
    #[concordium(size_length = 1)]
    pub claims: Vec<QualificationClaim>,
}

fn valid_label(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= MAX_LABEL_BYTES
}

fn valid_url(value: &str) -> bool {
    if value.len() > MAX_URL_BYTES {
        return false;
    }
    let Ok(url) = IriStr::new(value) else {
        return false;
    };
    url.scheme_str().eq_ignore_ascii_case("https")
        && url.authority_components().is_some_and(|authority| {
            !authority.host().is_empty()
                && authority.userinfo().is_none()
                && authority
                    .port()
                    .is_none_or(|port| port.is_empty() || port.parse::<u16>().is_ok())
        })
}

#[receive(
    contract = "marketplace",
    name = "setMyQualifications",
    parameter = "QualificationProfile",
    error = "ContractError",
    mutable,
    enable_logger
)]
fn set_my_qualifications(
    ctx: &ReceiveContext,
    host: &mut Host<State>,
    logger: &mut Logger,
) -> Result<(), ContractError> {
    let specialist = sender(ctx)?;
    let profile: QualificationProfile = parameter(ctx.parameter_cursor())?;
    let revision = profile.revision;
    let state = host.state_mut();
    ensure!(
        profile.claims.len() <= MAX_CLAIMS && revision > 0,
        ContractError::InvalidProfile
    );
    // A portfolio can contain up to 16 long verification URLs. Keep one entry
    // handle so replacing it does not decode the entire old portfolio twice.
    let entry = state.profiles.entry(specialist);
    if let Entry::Occupied(last) = &entry {
        ensure!(
            revision > last.get_ref().revision,
            ContractError::InvalidProfile
        );
    }
    // At most 16 references are sorted; the published claims keep their order.
    let mut seen = Vec::with_capacity(profile.claims.len());
    for claim in &profile.claims {
        let Err(position) = seen.binary_search(&claim) else {
            return Err(ContractError::InvalidProfile);
        };
        seen.insert(position, claim);
        match claim {
            QualificationClaim::Web3Id { qualification } => {
                ensure!(
                    state.qualifications.get(qualification).is_some(),
                    ContractError::InvalidQualification
                );
            }
            QualificationClaim::External {
                title,
                issuer,
                verification_url,
            } => {
                ensure!(
                    valid_label(title) && valid_label(issuer) && valid_url(verification_url),
                    ContractError::InvalidProfile
                );
            }
        }
    }
    match entry {
        Entry::Vacant(new) => {
            new.insert(profile);
        }
        Entry::Occupied(mut old) => old.modify(|value| *value = profile),
    }
    logger.log(&Event::ProfileQualificationsSet {
        specialist,
        revision,
    })?;
    Ok(())
}

#[receive(
    contract = "marketplace",
    name = "viewQualifications",
    parameter = "AccountAddress",
    return_value = "Option<QualificationProfile>",
    error = "ContractError"
)]
fn view_qualifications(
    ctx: &ReceiveContext,
    host: &Host<State>,
) -> Result<Option<QualificationProfile>, ContractError> {
    let account = canonical(parameter(ctx.parameter_cursor())?);
    Ok(host
        .state()
        .profiles
        .get(&account)
        .map(|profile| profile.clone()))
}
