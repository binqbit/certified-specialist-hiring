// Local SDK interoperability test. The Rust harness supplies fresh synthetic issuer commitments on stdin.
import { readFileSync } from 'node:fs';
import { statements } from '../src/booking.ts';
import { createWeb3IdDID } from '@concordium/web-sdk/web3-id';
import { getVerifiablePresentation } from '@concordium/web-sdk/wasm';

const fixture = JSON.parse(readFileSync(0, 'utf8'));
const [query] = statements(fixture.registry);
const [registry] = query.idQualifier.issuers;
const id = createWeb3IdDID(fixture.network, fixture.holder, registry.index, registry.subindex);
const request = {
  challenge: fixture.challenge,
  credentialStatements: [{
    id,
    type: ['VerifiableCredential', 'ConcordiumVerifiableCredential', fixture.credentialType],
    statement: query.statement,
  }],
};
const presentation = getVerifiablePresentation({
  request,
  globalContext: fixture.globalContext,
  commitmentInputs: [fixture.credential],
});
process.stdout.write(JSON.stringify(presentation));
