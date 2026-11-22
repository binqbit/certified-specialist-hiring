use super::*;

pub fn attestation_message(
    config: &Config,
    contract: ContractAddress,
    id: Digest,
    terms_digest: Digest,
    proof: &Attestation,
) -> Vec<u8> {
    let mut bytes = Vec::from(&b"CSH:confirmRequest:v2"[..]);
    bytes.extend_from_slice(&config.network);
    bytes.extend(to_bytes(&contract));
    bytes.extend(to_bytes(&config.registry));
    bytes.extend_from_slice(&config.scope);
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
        proof,
    );
    ensure!(
        crypto.verify_ed25519_signature(state.config.verifier, proof.signature, &bytes),
        ContractError::InvalidAttestation
    );

    let module = host
        .contract_module_reference(state.config.registry)
        .map_err(|_| ContractError::RegistryUnavailable)?;
    ensure!(
        module == state.config.registry_module,
        ContractError::RegistryUnavailable
    );
    let mut response = host
        .invoke_contract_read_only(
            &state.config.registry,
            &proof.holder,
            EntrypointName::new_unchecked("credentialStatus"),
            Amount::zero(),
        )
        .map_err(|_| ContractError::RegistryUnavailable)?
        .ok_or(ContractError::RegistryUnavailable)?;
    ensure!(response.size() == 1, ContractError::RegistryUnavailable);
    match response
        .read_u8()
        .map_err(|_| ContractError::RegistryUnavailable)?
    {
        0 => Ok(()),
        1..=3 => Err(ContractError::CredentialInactive),
        _ => Err(ContractError::RegistryUnavailable),
    }
}
