export interface Qualification {
  title: string;
  issuer: string;
  url: string;
  policyId?: string;
}

export interface Programme {
  programmeId: string;
  title: string;
  issuer: string;
  sourceUrl: string;
  verificationUrl: string;
  rationale: string;
}
export interface Catalogue {
  specialties: { id: string; title: string; recommendations: Programme[] }[];
}
