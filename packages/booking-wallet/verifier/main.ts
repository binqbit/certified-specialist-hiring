import { detectConcordiumProvider } from '@concordium/browser-wallet-api-helpers';
import { ConcordiumGRPCClient } from '@concordium/web-sdk/grpc';
import { TransactionHash, isRejectTransaction } from '@concordium/web-sdk/types';
import { confirm, confirmationParameters, formatCCD, matchesConfirmation, present, type Authorization, type Challenge } from '../src/booking.ts';

declare const __CONFIRM_SCHEMA__: string;
const byId = <T extends HTMLElement>(name: string) => document.getElementById(name) as T;
const form = byId<HTMLFormElement>('lookup');
const input = byId<HTMLInputElement>('request');
const review = byId('review');
const details = byId('details');
const prove = byId<HTMLButtonElement>('prove');
const submit = byId<HTMLButtonElement>('confirm');
const status = byId('status');
let busy = false;
let active: Challenge | undefined;
let authorization: Authorization | undefined;

async function post<T>(path: string, body: unknown): Promise<T> {
  const response = await fetch(path, {
    method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body), cache: 'no-store', referrerPolicy: 'no-referrer',
  });
  if (!response.ok) throw Error(`Verifier rejected the request (HTTP ${response.status}). Review the booking again.`);
  return response.json();
}

function describe(challenge: Challenge) {
  details.replaceChildren();
  for (const [label, value] of [
    ['Network', challenge.network], ['Marketplace', `<${challenge.marketplace.index}, ${challenge.marketplace.subindex}>`],
    ['Client', challenge.buyer], ['Specialist', challenge.specialist],
    ['Work price', formatCCD(challenge.workPrice)], ['Work time', `${challenge.minutes} minutes`],
    ['Delivery deadline (UTC)', new Date(challenge.deadline).toISOString()],
    ['Issuer registry', `<${challenge.registry.index}, ${challenge.registry.subindex}>`],
    ['Credential type', challenge.credentialType], ['Qualification', challenge.qualificationCode],
    ['Your deposit', formatCCD(challenge.specialistDeposit)], ['Terms digest', challenge.termsDigest],
  ]) {
    const title = document.createElement('dt');
    title.textContent = label;
    const description = document.createElement('dd');
    description.textContent = value;
    details.append(title, description);
  }
}

function reset() {
  active = undefined;
  authorization = undefined;
  review.hidden = true;
}

async function run(action: () => Promise<void>) {
  if (busy) return;
  busy = true;
  for (const control of form.elements) (control as HTMLInputElement).disabled = true;
  prove.disabled = submit.disabled = true;
  try { await action(); }
  catch (e) { status.textContent = e instanceof Error ? e.message : 'Wallet unavailable or request declined.'; }
  finally {
    busy = false;
    for (const control of form.elements) (control as HTMLInputElement).disabled = false;
    prove.disabled = !active || !!authorization;
    submit.disabled = !active || !authorization;
  }
}
input.addEventListener('input', reset);
form.addEventListener('submit', event => {
  event.preventDefault();
  void run(async () => {
    reset();
    status.textContent = 'Reading finalized booking terms…';
    const requestId = input.value.toLowerCase();
    const challenge = await post<Challenge>('/v1/challenges', { requestId });
    if (challenge.requestId !== requestId) throw Error('The verifier returned a different request.');
    describe(challenge);
    active = challenge;
    review.hidden = false;
    status.textContent = '';
  });
});
prove.addEventListener('click', () => void run(async () => {
  const challenge = active!;
  const wallet = await detectConcordiumProvider();
  await wallet.requestAccounts();
  const presentation = await present(wallet, challenge);
  try {
    const attestation = await post<Authorization>('/v1/presentations', { challenge: challenge.challenge, presentation });
    confirmationParameters(challenge, attestation, __CONFIRM_SCHEMA__);
    authorization = attestation;
  } catch (error) {
    reset();
    throw error;
  }
  status.textContent = 'Qualification verified. Confirm the displayed deposit in your wallet to book the work.';
}));
submit.addEventListener('click', () => void run(async () => {
  const wallet = await detectConcordiumProvider();
  const challenge = active!;
  const attestation = authorization!;
  reset();
  let hash: string;
  try {
    hash = await confirm(wallet, challenge, attestation, __CONFIRM_SCHEMA__);
  } catch (error) {
    const message = error instanceof Error ? error.message : 'Confirmation interrupted.';
    throw Error(`${message} Check wallet activity before requesting a new confirmation.`);
  }
  status.textContent = `Booking transaction submitted. Waiting for finalization. ${hash}`;
  try {
    const client = new ConcordiumGRPCClient(await wallet.grpcTransport);
    const { summary } = await client.waitForTransactionFinalization(TransactionHash.fromHexString(hash), 90_000);
    const genesis = await wallet.getSelectedChain();
    if (genesis?.toLowerCase() !== challenge.genesisHash) {
      status.textContent = `Wallet network changed. Check the transaction on ${challenge.network}. ${hash}`;
    } else if (matchesConfirmation(summary, hash, challenge, attestation)) {
      status.textContent = `Booking confirmed in a finalized block. ${hash}`;
    } else if (summary && isRejectTransaction(summary)) {
      status.textContent = `The contract transaction was rejected. ${hash}`;
    } else {
      status.textContent = `Transaction finalized. The expected booking update could not be verified. ${hash}`;
    }
  } catch {
    status.textContent = `Finalization is unknown. Check the transaction before retrying. ${hash}`;
  }
}));
