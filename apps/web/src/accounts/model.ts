import type { Offer } from '../marketplace/model';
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
export interface AccountProfile {
  address: string;
  network: 'testnet';
  avatarUrl: string | null;
  offers: Offer[];
}
