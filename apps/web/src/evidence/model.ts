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
