import { useCallback, useEffect, useRef, useState } from 'react';

export interface Actor {
  id: string;
  name: string;
  avatarUrl: string | null;
}
export interface Session {
  actor: Actor | null;
  localPersonas: Actor[];
  walletNetwork: 'testnet' | null;
}
export interface Qualification {
  title: string;
  issuer: string;
  url: string;
  policyId?: string;
}
export interface GitHubObservation {
  id: string;
  repository: string;
  kind: 'repository' | 'pullRequest';
  checkedAt: string;
  language?: string;
  pullRequest?: number;
  title?: string;
  author?: string;
  state?: 'open' | 'closed';
  mergedAt?: string;
}

export interface WebpageObservation {
  id: string;
  url: string;
  observedAt: string;
  finalUrl: string;
  title: string;
  excerpt: string;
}

export interface EvidenceSource {
  excerpt?: string;
  role?: string;
  contribution?: string;
  github?: GitHubObservation;
  webpage?: WebpageObservation;
  title: string;
  url: string;
  observedOn: string;
}
export interface DeadlineRate {
  withinDays: number;
  multiplierBps: number;
}
export interface BriefRequirements {
  estimatedMinutes: number | null;
  latestDeadline: string | null;
  specialty: string | null;
  acceptedPolicyIds: string[];
  preferredPolicyIds: string[];
  sharedEvidence: EvidenceSource[];
}
export interface Offer {
  deadlineRates?: DeadlineRate[];
  evidence?: EvidenceSource[];
  id: string;
  ownerId: string;
  ownerName: string;
  ownerAvatarUrl: string | null;
  title: string;
  specialty: string;
  description: string;
  hourlyRateMicroCcd: number;
  qualifications: Qualification[];
  published: boolean;
  revision: number;
}
export interface AccountProfile {
  address: string;
  network: 'testnet';
  avatarUrl: string | null;
  offers: Offer[];
}
export interface Brief {
  requirements?: BriefRequirements;
  id: string;
  ownerId: string;
  title: string;
  description: string;
  criteria: string;
  targetBudgetMicroCcd?: number | null;
  budgetMicroCcd: number;
  remainingBudgetMicroCcd: number;
  deadline: string;
  revision: number;
}
export interface Terms {
  proposedBy: 'specialist' | 'specialistAgent' | 'clientAgent';
  clientApproved: boolean;
  specialistApproved: boolean;
  revision: number;
  scope: string;
  criteria: string;
  priceMicroCcd: number;
  minutes: number;
  deadline: string;
}
export interface Proposal {
  id: string;
  clientId: string;
  specialistId: string;
  offerId: string;
  offerTitle: string;
  specialistName: string;
  briefId: string;
  briefRevision: number;
  offerRevision: number;
  title: string;
  description: string;
  criteria: string;
  deadline: string;
  qualifications: Qualification[];
  requiredQualification: Qualification | null;
  status: 'invited' | 'quoted' | 'agreed' | 'declined' | 'legacyReview';
  revision: number;
  versions: Terms[];
}
export class ApiError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
  }
}
export function message(error: unknown) {
  if (error instanceof TypeError)
    return 'Connection interrupted. Check your connection and try again.';
  return error instanceof Error
    ? error.message
    : 'The request could not be completed.';
}

export async function api<T>(
  path: string,
  init: RequestInit = {},
  actor?: string,
): Promise<T> {
  const headers = new Headers(init.headers);
  headers.set('Accept', 'application/json');
  if (init.method && init.method !== 'GET') {
    headers.set('X-CSH-Request', '1');
    if (init.body && !headers.has('Content-Type'))
      headers.set('Content-Type', 'application/json');
  }
  if (actor) headers.set('X-CSH-Actor', actor);
  const response = await fetch('/api' + path, {
    ...init,
    headers,
    credentials: 'same-origin',
    cache: 'no-store',
  });
  if (!response.ok) {
    const data = await response.json().catch(() => ({}));
    if (response.status === 401 || (actor && response.status === 409))
      window.dispatchEvent(new Event('csh-session-check'));
    throw new ApiError(
      response.status,
      typeof data.error === 'string'
        ? data.error
        : 'Request failed (' + response.status + ').',
    );
  }
  return response.status === 204 ? (undefined as T) : response.json();
}

export function useQuery<T>(
  path: string,
  actor?: string,
  pollWhile?: (data: T) => boolean,
) {
  const [attempt, setAttempt] = useState(0);
  const key = JSON.stringify([path, actor, attempt]);
  const [state, setState] = useState<{
    key: string;
    data?: T;
    error?: string;
    errorStatus?: number;
  }>({ key: '' });
  useEffect(() => {
    const controller = new AbortController();
    let timer: number | undefined;
    async function read() {
      try {
        const data = await api<T>(path, { signal: controller.signal }, actor);
        if (controller.signal.aborted) return;
        setState({ key, data });
        if (pollWhile?.(data)) timer = window.setTimeout(read, 3000);
      } catch (e) {
        if (controller.signal.aborted) return;
        setState({
          key,
          error: message(e),
          errorStatus: e instanceof ApiError ? e.status : undefined,
        });
      }
    }
    void read();
    return () => {
      controller.abort();
      window.clearTimeout(timer);
    };
  }, [path, actor, key, pollWhile]);
  return {
    ...(state.key === key ? state : {}),
    reload: () => setAttempt((n) => n + 1),
  };
}

export function useWrite(actor: Actor) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [conflict, setConflict] = useState(false);
  const lock = useRef(false);
  const intent = useRef({ content: '', key: '' });
  const mounted = useRef(false);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  const write = useCallback(
    async <T>(
      path: string,
      body: unknown,
      method: 'POST' | 'PUT' = 'POST',
    ): Promise<T | undefined> => {
      if (lock.current) return;
      lock.current = true;
      setBusy(true);
      setError('');
      setConflict(false);
      const encoded = JSON.stringify(body);
      const content = JSON.stringify([actor.id, method, path, encoded]);
      if (intent.current.content !== content)
        intent.current = { content, key: crypto.randomUUID() };
      try {
        const data = await api<T>(
          path,
          {
            method,
            body: encoded,
            headers: { 'Idempotency-Key': intent.current.key },
          },
          actor.id,
        );
        if (mounted.current) return data;
      } catch (e) {
        if (mounted.current) {
          setError(message(e));
          setConflict(e instanceof ApiError && e.status === 409);
        }
      } finally {
        lock.current = false;
        if (mounted.current) setBusy(false);
      }
    },
    [actor.id],
  );
  return { write, busy, error, conflict };
}
