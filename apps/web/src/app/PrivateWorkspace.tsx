import { lazy } from 'react';
import type { Actor } from '../accounts/model';
import { Empty, GoLink } from '../shared/ui';
import { Workspace } from './workspace';
import { workspaceTab } from './navigation';

const BriefForm = lazy(() => import('../marketplace/briefs').then(m => ({ default: m.BriefForm })));
const BriefView = lazy(() => import('../marketplace/briefs').then(m => ({ default: m.BriefView })));
const OfferForm = lazy(() => import('../marketplace/offers').then(m => ({ default: m.OfferForm })));
const EditOffer = lazy(() => import('../marketplace/offers').then(m => ({ default: m.EditOffer })));
const Share = lazy(() => import('../marketplace/share'));
const ProposalView = lazy(() => import('../marketplace/proposals'));
const WorkWorkspace = lazy(() =>
  import('../work/WorkWorkspace').then((module) => ({
    default: module.WorkWorkspace,
  })),
);

export default function PrivateWorkspace({
  group,
  id,
  mode,
  args,
  actor,
  refreshProfile,
}: {
  group: string;
  id?: string;
  mode?: string;
  args: URLSearchParams;
  actor: Actor;
  refreshProfile: () => Promise<void>;
}) {
  if (group === 'workspace' && !mode) {
    const tab = workspaceTab(id ?? 'briefs');
    if (tab) return <Workspace actor={actor} refreshProfile={refreshProfile} tab={tab.id} />;
  }
  if (group === 'briefs' && id === 'new' && !mode)
    return <BriefForm actor={actor} offer={args.get('offer') || undefined} />;
  if (group === 'briefs' && id && (!mode || mode === 'edit'))
    return <BriefView actor={actor} id={id} edit={mode === 'edit'} offer={args.get('offer') || undefined} />;
  if (group === 'offers' && id === 'new' && !mode)
    return <OfferForm actor={actor} />;
  if (group === 'offers' && id && mode === 'edit')
    return <EditOffer actor={actor} id={id} />;
  if (group === 'share' && id && !mode)
    return (
      <Share actor={actor} id={id} briefId={args.get('brief') || undefined} />
    );
  if (group === 'proposals' && id && mode === 'work')
    return <WorkWorkspace id={id} actor={actor} />;
  if (group === 'proposals' && id && (!mode || mode === 'quote'))
    return <ProposalView actor={actor} id={id} quote={mode === 'quote'} />;
  return (
    <Empty
      title="Page unavailable"
      action={<GoLink to="/">Browse directory</GoLink>}
    />
  );
}
