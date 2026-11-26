import { useEffect, useState } from 'react';
import { ChevronRight, Copy } from 'lucide-react';
import type { AccountProfile } from './model';
import { useQuery } from '../shared/api';
import { accountPath } from './account-links';
import { go } from '../app/navigation';
import { PortfolioPanel } from '../qualifications/portfolio';
import { Avatar } from './Avatar';
import { Back, ErrorBox, Loading } from '../shared/ui';
import { ccd } from '../shared/format';
import '../app/workspace.css';
import './public-account.css';

function ProfileView({ profile }: { profile: AccountProfile }) {
  const chain = useQuery<{ configured: boolean }>('/chain');
  const [copyStatus, setCopyStatus] = useState('');
  async function copyAddress() {
    try {
      await navigator.clipboard.writeText(profile.address);
      setCopyStatus('Address copied.');
    } catch {
      setCopyStatus('Select the address to copy it manually.');
    }
  }
  return (
    <article className="workspace-home public-account">
      <header className="page-title">
        <div className="public-account-heading">
          <Avatar name={profile.address} src={profile.avatarUrl} />
          <div>
            <small>Concordium Testnet</small>
            <h1>Concordium account</h1>
          </div>
        </div>
        <div className="public-account-address">
          <code>{profile.address}</code>
          <button type="button" className="text-link" onClick={copyAddress}>
            <Copy size={15} /> Copy address
          </button>
          <span className="quiet" role="status">
            {copyStatus}
          </span>
        </div>
      </header>
      <section className="listing" aria-labelledby="published-services">
        <div className="section-head">
          <h2 id="published-services">Published services</h2>
        </div>
        {profile.offers.length === 0 ? (
          <p className="muted">No published services for this address.</p>
        ) : (
          <ul className="rows">
            {profile.offers.map((offer) => (
              <li key={offer.id}>
                <a href={'/offers/' + encodeURIComponent(offer.id)}>
                  <div>
                    <strong>{offer.title}</strong>
                    <small>{offer.specialty}</small>
                  </div>
                  <span className="list-price">
                    {ccd(offer.hourlyRateMicroCcd)} CCD / hr
                  </span>
                  <ChevronRight className="row-arrow" size={17} />
                </a>
              </li>
            ))}
          </ul>
        )}
      </section>
      {chain.data?.configured && <PortfolioPanel account={profile.address} />}
    </article>
  );
}

export default function PublicAccount({ address }: { address: string }) {
  const profile = useQuery<AccountProfile>(accountPath(address));
  const canonical = profile.data?.address;
  const unavailable = profile.errorStatus === 404;
  const invalid = profile.errorStatus === 400;
  useEffect(() => {
    if (
      canonical &&
      canonical !== address &&
      location.pathname === accountPath(address)
    )
      go(accountPath(canonical), { replace: true });
  }, [address, canonical]);
  return (
    <>
      <Back to="/">Directory</Back>
      {profile.error ? (
        <ErrorBox retry={invalid || unavailable ? undefined : profile.reload}>
          {unavailable
            ? 'Public wallet accounts are unavailable in this workspace.'
            : profile.error}
        </ErrorBox>
      ) : profile.data && canonical === address ? (
        <ProfileView profile={profile.data} />
      ) : (
        <Loading />
      )}
    </>
  );
}
