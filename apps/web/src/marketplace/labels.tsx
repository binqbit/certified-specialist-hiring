import { BriefcaseBusiness, Cloud, Database, Layers3 } from 'lucide-react';
import type { Proposal } from './model';

export const statusLabel: Record<Proposal['status'], string> = {
  invited: 'Brief shared',
  quoted: 'Quote ready',
  agreed: 'Terms agreed',
  legacyReview: 'Specialist approval needed',
  declined: 'Closed',
};
export function Status({ value }: { value: Proposal['status'] }) {
  return <span className={'status ' + value}>{statusLabel[value]}</span>;
}
export function specialtyIcon(value: string) {
  const text = value.toLowerCase();
  return text.includes('cloud')
    ? Cloud
    : text.includes('data')
      ? Database
      : text.includes('platform')
        ? Layers3
        : BriefcaseBusiness;
}
export function Specialty({ value }: { value: string }) {
  const Icon = specialtyIcon(value);
  return (
    <span className="specialty">
      <Icon size={15} aria-hidden="true" />
      {value}
    </span>
  );
}
