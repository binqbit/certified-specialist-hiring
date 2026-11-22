use super::*;

pub fn qualification_message(policy: &QualificationPolicy) -> Vec<u8> {
    let mut bytes = Vec::from(&b"CSH:qualification:v1"[..]);
    bytes.extend(to_bytes(policy));
    bytes
}

pub fn attestation_message(
    config: &Config,
    contract: ContractAddress,
    id: Digest,
    terms_digest: Digest,
    qualification: Digest,
    proof: &Attestation,
) -> Vec<u8> {
    let mut bytes = Vec::from(&b"CSH:confirmRequest:v3"[..]);
    bytes.extend_from_slice(&config.network);
    bytes.extend(to_bytes(&contract));
    bytes.extend_from_slice(&qualification);
    bytes.extend_from_slice(&id);
    bytes.extend_from_slice(&terms_digest);
    bytes.extend_from_slice(&proof.holder.0);
    bytes.extend_from_slice(&proof.nonce);
    bytes.extend(to_bytes(&proof.expires_at));
    bytes
}

pub(super) fn verify(
    ctx: &ReceiveContext,
    host: &Host<State>,
    crypto: &CryptoPrimitives,
    input: &ConfirmRequest,
    qualification: Digest,
) -> Result<(), ContractError> {
    let now = ctx.metadata().slot_time();
    let proof = &input.attestation;
    ensure!(now < proof.expires_at, ContractError::AttestationExpired);
    ensure!(
        proof.expires_at.timestamp_millis() - now.timestamp_millis() <= 300_000,
        ContractError::InvalidAttestation
    );
    let state = host.state();
    ensure!(
        !state.consumed_nonces.contains(&proof.nonce),
        ContractError::NonceUsed
    );
    let bytes = attestation_message(
        &state.config,
        ctx.self_address(),
        input.id,
        input.terms_digest,
        qualification,
        proof,
    );
    ensure!(
        crypto.verify_ed25519_signature(state.config.verifier, proof.signature, &bytes),
        ContractError::InvalidAttestation
    );

    let policy = state
        .qualifications
        .get(&qualification)
        .ok_or(ContractError::InvalidQualification)?;
    check_policy_registry(host, &policy)?;
    let status: u8 = cis4_view(host, policy.registry, "credentialStatus", &proof.holder)?;
    match status {
        0 => (),
        1..=3 => return Err(ContractError::CredentialInactive),
        _ => return Err(ContractError::RegistryUnavailable),
    }
    let entry: CredentialEntry =
        cis4_view(host, policy.registry, "credentialEntry", &proof.holder)?;
    ensure!(
        entry.schema.hash == Some(policy.schema_hash) && entry.holder == proof.holder,
        ContractError::InvalidQualification
    );
    Ok(())
}

pub(super) fn check_policy_registry(
    host: &Host<State>,
    policy: &QualificationPolicy,
) -> Result<(), ContractError> {
    let module = host
        .contract_module_reference(policy.registry)
        .map_err(|_| ContractError::RegistryUnavailable)?;
    ensure!(
        module == policy.registry_module,
        ContractError::RegistryUnavailable
    );
    let key: PublicKeyEd25519 = cis4_view(host, policy.registry, "issuer", &())?;
    let metadata: RegistryMetadata = cis4_view(host, policy.registry, "registryMetadata", &())?;
    ensure!(
        key == policy.issuer_key
            && metadata.credential_type == policy.credential_type
            && metadata.schema.hash == Some(policy.schema_hash),
        ContractError::InvalidQualification
    );
    Ok(())
}

// CIS-4 records use u16-sized metadata URLs and a u8-sized credential type.
#[derive(Deserial)]
struct RegistryMetadata {
    _issuer_metadata: MetadataUrl,
    #[concordium(size_length = 1)]
    credential_type: String,
    schema: MetadataUrl,
}

#[derive(Deserial)]
struct CredentialEntry {
    holder: PublicKeyEd25519,
    _holder_revocable: bool,
    _valid_from: Timestamp,
    _valid_until: Option<Timestamp>,
    _metadata: MetadataUrl,
    schema: MetadataUrl,
    _revocation_nonce: u64,
}

fn cis4_view<P: Serial, R: Deserial>(
    host: &Host<State>,
    registry: ContractAddress,
    entrypoint: &'static str,
    parameter: &P,
) -> Result<R, ContractError> {
    let unavailable = ContractError::RegistryUnavailable;
    let mut response = host
        .invoke_contract_read_only(
            &registry,
            parameter,
            EntrypointName::new_unchecked(entrypoint),
            Amount::zero(),
        )
        .map_err(|_| unavailable)?
        .ok_or(unavailable)?;
    let value = response.get().map_err(|_| unavailable)?;
    ensure!(
        response.read(&mut [0]).map_err(|_| unavailable)? == 0,
        unavailable
    );
    Ok(value)
}
