import type { SmartContractParameters } from '@concordium/browser-wallet-api-helpers';
import { AccountAddress, Parameter } from '@concordium/web-sdk/types';

interface Reviewer {
  account: string;
  first: string;
  repeat: string;
  fallback: string;
  revision: string;
  termsHash: string;
}
export interface FundingReview {
  requestId: string;
  agreementHash: string;
  termsDigest: string;
  policy: string;
  policyId: string;
  policyHash: string;
  windowsHours: number[];
  buyer: string;
  specialist: string;
  minutes: number;
  deadline: string;
  expiresAt: string;
  workPrice: string;
  buyerDeposit: string;
  specialistDeposit: string;
  amount: string;
  panel: {
    members: Reviewer[];
    threshold: number;
    fallback: Reviewer;
    first: string;
    repeat: string;
    budget: string;
  };
}
interface FundingPayload {
  request: {
    id: bigint[];
    salt: bigint[];
    terms: {
      specialist: string;
      minutes: bigint;
      work_price: string;
      buyer_deposit: string;
      specialist_deposit: string;
      deadline: string;
      expires_at: string;
      agreement_hash: bigint[];
      qualification: bigint[];
      panel_digest: bigint[];
      policy_hash: bigint[];
    };
    panel: {
      list: unknown;
      members: string[];
      threshold: bigint;
      fallback: string;
    };
  };
  policy_document: bigint[];
  windows: {
    response_ms: bigint;
    first_ms: bigint;
    repeat_ms: bigint;
    fallback_ms: bigint;
  };
}
const hex = (v: ArrayLike<number | bigint>) =>
  Array.from(v, (n) => Number(n).toString(16).padStart(2, '0')).join('');
const text = new TextEncoder();
function bytes(raw: string) {
  if (!/^(?:[a-f0-9]{2})+$/.test(raw))
    throw Error('Invalid hexadecimal commitment.');
  return Uint8Array.from(raw.match(/../g)!, (v) => parseInt(v, 16));
}
function little64(value: bigint) {
  if (value < 0n || value > 0xffffffffffffffffn)
    throw Error('Invalid unsigned 64-bit value.');
  const out = new Uint8Array(8);
  new DataView(out.buffer).setBigUint64(0, value, true);
  return out;
}
async function digest(...parts: Uint8Array[]) {
  const joined = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let offset = 0;
  for (const p of parts) {
    joined.set(p, offset);
    offset += p.length;
  }
  return hex(new Uint8Array(await crypto.subtle.digest('SHA-256', joined)));
}

export interface FundingEncoding {
  schema: string;
  termsSchema: string;
  quoteSchema: string;
  parameter: string;
  audit: { index: string; subindex: string; module: string };
  review: FundingReview;
}

export async function fundingParameters(
  prepared: FundingEncoding,
  signer: string,
): Promise<SmartContractParameters> {
  const {
    schema,
    termsSchema,
    quoteSchema,
    parameter: encoded,
    review: r,
    audit,
  } = prepared;
  const parameter = Parameter.fromHexString(encoded);
  const args = Parameter.parseWithSchemaTypeBase64(parameter, schema);
  const { request, policy_document, windows } =
    args as unknown as FundingPayload;
  const t = request.terms,
    p = request.panel;
  const buyer = AccountAddress.fromBase58(r.buyer);
  const reviewer = (a: Reviewer) => ({
    account: a.account,
    revision: BigInt(a.revision),
    terms_hash: Array.from(bytes(a.termsHash)),
    fees: {
      first_round: a.first,
      repeat_round: a.repeat,
      fallback: a.fallback,
    },
  });
  const quote = {
    list: p.list,
    members: r.panel.members.map(reviewer),
    threshold: r.panel.threshold,
    fallback: reviewer(r.panel.fallback),
    first_round_fee: r.panel.first,
    repeat_round_fee: r.panel.repeat,
    arbitration_budget: r.panel.budget,
  };
  const encodedTerms = bytes(
    Parameter.toHexString(Parameter.fromBase64SchemaType(termsSchema, t)),
  );
  const encodedQuote = bytes(
    Parameter.toHexString(
      Parameter.fromBase64SchemaType(
        quoteSchema,
        quote as SmartContractParameters,
      ),
    ),
  );
  const canonicalBuyer = new Uint8Array(
    AccountAddress.toBuffer(AccountAddress.getAlias(buyer, 0)),
  );
  const [id, terms, policy, panel] = await Promise.all([
    digest(
      text.encode('CSH:request:v1'),
      canonicalBuyer,
      Uint8Array.from(request.salt, Number),
    ),
    digest(text.encode('CSH:terms:v3'), canonicalBuyer, encodedTerms),
    digest(text.encode(r.policy)),
    digest(
      text.encode('CSH:panel:v1'),
      little64(BigInt(audit.index)),
      little64(BigInt(audit.subindex)),
      bytes(audit.module),
      encodedQuote,
    ),
  ]);
  const durations = [
    windows.response_ms,
    windows.first_ms,
    windows.repeat_ms,
    windows.fallback_ms,
  ];
  const policyHash = await digest(
    text.encode('CSH:audit-policy:v1'),
    bytes(policy),
    ...durations.map((v) => little64(BigInt(v))),
  );
  if (
    Parameter.toHexString(Parameter.fromBase64SchemaType(schema, args)) !==
      encoded ||
    !AccountAddress.isAlias(AccountAddress.fromBase58(signer), buyer) ||
    hex(request.id) !== r.requestId ||
    id !== r.requestId ||
    terms !== r.termsDigest ||
    hex(t.agreement_hash) !== r.agreementHash ||
    hex(t.qualification) !== r.policyId ||
    panel !== hex(t.panel_digest) ||
    policy !== hex(policy_document) ||
    r.windowsHours.length !== 4 ||
    policyHash !== r.policyHash ||
    policyHash !== hex(t.policy_hash) ||
    durations.some(
      (v, i) => BigInt(v) !== BigInt(r.windowsHours[i]) * 3600000n,
    ) ||
    Number(p.threshold) !== r.panel.threshold ||
    p.fallback !== r.panel.fallback.account ||
    p.members.length !== r.panel.members.length ||
    p.members.some((a, i) => a !== r.panel.members[i].account) ||
    String(t.work_price) !== r.workPrice ||
    String(t.buyer_deposit) !== r.buyerDeposit ||
    String(t.specialist_deposit) !== r.specialistDeposit ||
    t.specialist !== r.specialist ||
    Number(t.minutes) !== r.minutes ||
    Date.parse(t.deadline) !== Date.parse(r.deadline) ||
    Date.parse(t.expires_at) !== Date.parse(r.expiresAt) ||
    BigInt(r.amount) !== BigInt(r.workPrice) + BigInt(r.buyerDeposit)
  )
    throw Error(
      'The payment payload differs from the reviewed terms, panel or dispute policy.',
    );
  return args as SmartContractParameters;
}
