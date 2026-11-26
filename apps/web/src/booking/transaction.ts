import type { SmartContractParameters } from '@concordium/browser-wallet-api-helpers';
import { CcdAmount, Parameter } from '@concordium/web-sdk/types';
import {
  checkWallet, confirm, confirmationParameters, present, type Authorization, type Overtime,
} from 'qualified-booking-wallet/src/booking.ts';
import { fundingParameters, reviewedPolicyHash } from 'qualified-booking-wallet/src/funding.ts';
import { connection, sendUpdate, type DeploymentPin } from '../wallet/transactions';
import { api } from '../shared/api';
import type { WalletCall } from '../wallet/WalletAttempts';
import { checkAgreement } from './agreement';
import type { Actor } from '../accounts/model';
import type { Proposal } from '../marketplace/model';
import type { Booking, Prepared, PinnedChallenge } from './model';

export async function submit(
  state: Booking,
  actor: Actor,
  method:
    | 'submitAuditableRequest'
    | 'submitWorkRequest'
    | 'withdrawRequest'
    | 'expireRequest',
  prepared?: Prepared,
  beforeSign?: (update: WalletCall) => Promise<void>,
) {
  if (prepared) {
    const expected = state.workFunding
      ? 'submitWorkRequest'
      : 'submitAuditableRequest';
    if (
      method !== expected ||
      (prepared.method ?? 'submitAuditableRequest') !== expected ||
      (state.workFunding &&
        (!state.workFunding.deliveryKey ||
          prepared.review.delivery?.deliveryKey !==
            state.workFunding.deliveryKey))
    )
      throw Error(
        'Refresh the booking and review its funding method and delivery key.',
      );
  }
  const schema = prepared?.schema || state.digestSchema;
  const parameter = prepared
    ? Parameter.fromHexString(prepared.parameter)
    : Parameter.fromBase64SchemaType(
        schema,
        state.requestId!.match(/../g)!.map((b) => parseInt(b, 16)),
      );
  const args = prepared
    ? await fundingParameters(
        prepared,
        actor.id.replace(/^wallet:testnet:/, ''),
      )
    : Parameter.parseWithSchemaTypeBase64(parameter, schema);
  const amount = CcdAmount.fromMicroCcd(BigInt(prepared?.review.amount || '0'));
  return sendUpdate(
    state,
    actor,
    method,
    schema,
    parameter,
    args as SmartContractParameters,
    amount,
    'marketplace',
    () => beforeSign?.({ receiveName: 'marketplace.' + method, parameter: Parameter.toHexString(parameter), amount: String(amount.microCcdAmount) }),
  );
}

export async function walletUpdate(
  state: DeploymentPin,
  actor: Actor,
  method: 'setDayAvailability' | 'setOffer',
  schema: string,
  encoded: string,
) {
  const parameter = Parameter.fromHexString(encoded);
  const args = Parameter.parseWithSchemaTypeBase64(parameter, schema);
  if (
    Parameter.toHexString(Parameter.fromBase64SchemaType(schema, args)) !==
    encoded
  )
    throw Error('Invalid contract parameter.');
  return sendUpdate(
    state,
    actor,
    method,
    schema,
    parameter,
    args as SmartContractParameters,
    CcdAmount.fromMicroCcd(0n),
  );
}

export async function prove(state: Booking, p: Proposal, actor: Actor) {
  const q = state.request;
  if (!q || !state.requestId || !state.review)
    throw Error('Refresh the funded request and review its terms.');
  if ((await reviewedPolicyHash(state.review)) !== q.policyHash)
    throw Error(
      'The displayed review and delivery terms differ from the funded booking.',
    );
  await checkAgreement(p, state.review);
  const challenge = await api<PinnedChallenge>(
    '/chain/challenges',
    { method: 'POST', body: JSON.stringify({ requestId: state.requestId }) },
    actor.id,
  );
  if (
    challenge.requestId !== state.requestId ||
    challenge.termsDigest !== q.termsDigest ||
    challenge.agreementHash !== q.agreementHash ||
    challenge.policyId !== q.policyId ||
    challenge.genesisHash !== state.genesisHash ||
    challenge.marketplaceModule !== state.marketplaceModule ||
    challenge.marketplace.index !== state.marketplace.index ||
    challenge.marketplace.subindex !== state.marketplace.subindex ||
    challenge.workPrice !== q.workPrice ||
    challenge.specialistDeposit !== q.specialistDeposit ||
    challenge.buyer !== state.review.buyer ||
    challenge.specialist !== state.review.specialist ||
    challenge.minutes !== p.versions.at(-1)?.minutes ||
    challenge.deadline !== Date.parse(q.deadline)
  )
    throw Error(
      'The verifier returned different terms. Refresh before continuing.',
    );
  const { wallet } = await connection(state, actor);
  const presentation = await present(wallet, challenge);
  const auth = await api<Authorization>(
    '/chain/presentations',
    {
      method: 'POST',
      body: JSON.stringify({ challenge: challenge.challenge, presentation }),
    },
    actor.id,
  );
  confirmationParameters(challenge, auth, state.confirmSchema);
  return { challenge, auth };
}
export async function confirmFunded(
  state: Booking,
  actor: Actor,
  proof: Awaited<ReturnType<typeof prove>>,
  overtime: readonly Overtime[] = [],
  beforeSign?: () => Promise<void>,
) {
  const { wallet } = await connection(state, actor);
  await checkWallet(wallet, proof.challenge);
  return confirm(
    wallet,
    proof.challenge,
    proof.auth,
    state.confirmSchema,
    overtime,
    beforeSign,
  );
}
