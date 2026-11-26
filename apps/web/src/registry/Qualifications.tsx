import { DocumentHash } from './DocumentHash';
import { useState } from 'react';
import { Field, Fields } from '../shared/ui';
import { bytes } from '../wallet/values';
import {
  bounded,
  digest,
  nextRevision,
  unsigned,
  type Claim,
  type Publisher,
} from './model';

function checkedClaim(claim: Claim) {
  if (claim.kind === 'web3Id')
    return { Web3Id: { qualification: bytes(digest(claim.policy)) } };
  const verification_url = bounded(claim.url, 2048, 'Verification URL');
  const url = new URL(verification_url);
  if (url.protocol !== 'https:' || url.username || url.password)
    throw Error('Use a public HTTPS verification URL without credentials.');
  return {
    External: {
      title: bounded(claim.title, 160, 'Award title'),
      issuer: bounded(claim.issuer, 160, 'Issuer name'),
      verification_url,
    },
  };
}

export function PortfolioSettings({ account, publish }: Publisher) {
  const [rows, setRows] = useState(() =>
    (account.profile?.claims || []).map((claim) => ({
      key: crypto.randomUUID(),
      claim,
    })),
  );
  function add(claim: Claim) {
    setRows((old) => [...old, { key: crypto.randomUUID(), claim }]);
  }
  function replace(key: string, claim: Claim) {
    setRows((old) =>
      old.map((row) => (row.key === key ? { key, claim } : row)),
    );
  }
  return (
    <form
      className="stack compact"
      onSubmit={(event) => {
        event.preventDefault();
        publish(() => {
          const claims = rows.map((row) => checkedClaim(row.claim));
          if (
            new Set(claims.map((claim) => JSON.stringify(claim))).size !==
            claims.length
          )
            throw Error('Each portfolio claim may appear only once.');
          return {
            method: 'setMyQualifications',
            args: { revision: nextRevision(account.profile?.revision), claims },
          };
        });
      }}
    >
      <p>
        Publish the qualifications you want linked publicly to this wallet.
        Clients can inspect each claim and its source.
      </p>
      {!rows.length && (
        <p className="muted">
          Your next portfolio revision contains no claims.
        </p>
      )}
      {rows.map(({ key, claim }) => (
        <div className="snapshot stack compact" key={key}>
          {claim.kind === 'web3Id' ? (
            <Field label="Published Web3 ID policy ID">
              <input
                required
                pattern="[a-fA-F0-9]{64}"
                value={claim.policy}
                onChange={(e) =>
                  replace(key, { ...claim, policy: e.target.value })
                }
              />
            </Field>
          ) : (
            <>
              <Fields>
                <Field label="Award title">
                  <input
                    required
                    value={claim.title}
                    onChange={(e) =>
                      replace(key, { ...claim, title: e.target.value })
                    }
                  />
                </Field>
                <Field label="Awarding organisation">
                  <input
                    required
                    value={claim.issuer}
                    onChange={(e) =>
                      replace(key, { ...claim, issuer: e.target.value })
                    }
                  />
                </Field>
              </Fields>
              <Field label="Public verification URL">
                <input
                  type="url"
                  required
                  placeholder="https://"
                  value={claim.url}
                  onChange={(e) =>
                    replace(key, { ...claim, url: e.target.value })
                  }
                />
              </Field>
            </>
          )}
          <button
            type="button"
            className="button secondary fit"
            onClick={() =>
              setRows((old) => old.filter((row) => row.key !== key))
            }
          >
            Remove claim
          </button>
        </div>
      ))}
      {rows.length < 16 && (
        <div className="actions">
          <button
            type="button"
            className="button secondary"
            onClick={() => add({ kind: 'web3Id', policy: '' })}
          >
            Add Web3 ID policy
          </button>
          <button
            type="button"
            className="button secondary"
            onClick={() =>
              add({ kind: 'external', title: '', issuer: '', url: '' })
            }
          >
            Add external award
          </button>
        </div>
      )}
      <button
        className="button primary fit"
        disabled={!rows.length && !account.profile?.claims.length}
      >
        Publish portfolio in Wallet
      </button>
    </form>
  );
}

export function ProgrammeSettings({ publish }: Publisher) {
  return (
    <form
      className="stack compact"
      onSubmit={(e) => {
        e.preventDefault();
        const data = new FormData(e.currentTarget);
        const field = (key: string) => String(data.get(key)).trim();
        publish(() => {
          const credential = bounded(field('type'), 255, 'Credential type');
          if (
            ['VerifiableCredential', 'ConcordiumVerifiableCredential'].includes(
              credential,
            )
          )
            throw Error(
              'Enter the issuer’s programme-specific credential type.',
            );
          return {
            method: 'publishQualification',
            args: {
              registry: {
                index: unsigned(field('index')),
                subindex: unsigned(field('subindex')),
              },
              registry_module: digest(field('module')),
              issuer_key: digest(field('issuer')),
              schema_hash: bytes(digest(field('schema'))),
              credential_type: credential,
              qualification_code: bounded(
                field('code'),
                31,
                'Qualification code',
              ),
            },
          };
        });
      }}
    >
      <p>
        Use the CIS-4 registry and public verification details published by the
        issuer. Clients decide which programmes to accept.
      </p>
      <Fields>
        <Field label="Registry index">
          <input required name="index" inputMode="numeric" pattern="[0-9]+" />
        </Field>
        <Field label="Registry subindex">
          <input
            required
            name="subindex"
            inputMode="numeric"
            pattern="[0-9]+"
            defaultValue="0"
          />
        </Field>
      </Fields>
      <Field label="Registry module reference">
        <input required name="module" pattern="[a-fA-F0-9]{64}" />
      </Field>
      <Field label="Issuer public key">
        <input required name="issuer" pattern="[a-fA-F0-9]{64}" />
      </Field>
      <DocumentHash
        label="Schema SHA-256"
        name="schema"
        fileLabel="Issuer schema file"
        help="Use the exact credential schema referenced by the issuer’s registry."
      />
      <Fields>
        <Field label="Credential type">
          <input required name="type" placeholder="ProfessionalQualification" />
        </Field>
        <Field label="Qualification code">
          <input required name="code" maxLength={31} />
        </Field>
      </Fields>
      <button className="button primary fit">
        Publish programme in Wallet
      </button>
    </form>
  );
}
