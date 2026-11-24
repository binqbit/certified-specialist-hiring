const testnetActorPrefix = 'wallet:testnet:';

export function walletAddress(actorId?: string): string | undefined {
  if (actorId?.startsWith(testnetActorPrefix))
    return actorId.slice(testnetActorPrefix.length) || undefined;
}

export function accountPath(address: string) {
  return '/accounts/' + encodeURIComponent(address);
}
