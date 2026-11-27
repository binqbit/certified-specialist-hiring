import { useEffect, useRef, useState } from 'react';
import { ArrowRight, Check, LogOut, Wallet } from 'lucide-react';
import { api, message } from '../shared/api';
import type { Session } from './model';
import { accountPath, walletAddress } from './account-links';
import { Avatar } from './Avatar';
import { Dialog, ErrorBox, Loading } from '../shared/ui';

async function provider() {
  const { detectConcordiumProvider } = await import(
    '@concordium/browser-wallet-api-helpers'
  );
  try {
    return await detectConcordiumProvider(1800);
  } catch {
    throw Error(
      'Open Concordium Wallet for Web in this browser and try again.',
    );
  }
}
export function useSession() {
  const [session, set] = useState<Session>();
  const [walletCheck, setWalletCheck] = useState<{
    actor: string;
    error?: string;
  }>();
  const [walletAttempt, setWalletAttempt] = useState(0);
  const [error, setError] = useState('');
  const channel = useRef<BroadcastChannel | null>(null);
  const seq = useRef(0);
  async function refresh() {
    const id = ++seq.current;
    try {
      const data = await api<Session>('/session');
      if (id === seq.current) {
        set(data);
        setError('');
      }
    } catch (e) {
      if (id === seq.current) {
        set(undefined);
        setError(message(e));
      }
    }
  }
  function accept(data: Session) {
    seq.current++;
    set(data);
    setError('');
    channel.current?.postMessage('changed');
  }
  function refreshProfile() {
    channel.current?.postMessage('profile-changed');
    return refresh();
  }
  useEffect(() => {
    void refresh();
    const bus =
      typeof BroadcastChannel === 'undefined'
        ? null
        : new BroadcastChannel('certified-workspace-session');
    channel.current = bus;
    const onChange = (event: MessageEvent) => {
      if (event.data !== 'profile-changed') set(undefined);
      void refresh();
    };
    const onFocus = () => {
      if (!document.hidden) void refresh();
    };
    bus?.addEventListener('message', onChange);
    window.addEventListener('csh-session-check', refresh);
    window.addEventListener('focus', onFocus);
    document.addEventListener('visibilitychange', onFocus);
    return () => {
      seq.current++;
      bus?.close();
      channel.current = null;
      window.removeEventListener('csh-session-check', refresh);
      window.removeEventListener('focus', onFocus);
      document.removeEventListener('visibilitychange', onFocus);
    };
  }, []);
  const walletActor = session?.actor?.id.startsWith('wallet:testnet:')
    ? session.actor.id
    : undefined;
  useEffect(() => {
    if (!walletActor) {
      setWalletCheck(undefined);
      return;
    }
    const actor = walletActor;
    let current = true;
    let cleanup = () => {};
    async function invalidate() {
      if (!current) return;
      current = false;
      cleanup();
      setWalletCheck(undefined);
      set(undefined);
      seq.current++;
      try {
        accept(
          await api<Session>('/session', { method: 'DELETE' }, walletActor),
        );
      } catch (e) {
        setError(message(e));
      }
    }
    async function watch() {
      try {
        const wallet = await provider();
        if (!current) return;
        wallet.on('accountChanged', invalidate);
        wallet.on('accountDisconnected', invalidate);
        wallet.on('chainChanged', invalidate);
        cleanup = () => {
          wallet.removeListener('accountChanged', invalidate);
          wallet.removeListener('accountDisconnected', invalidate);
          wallet.removeListener('chainChanged', invalidate);
        };
        const [account, chain, config, address] = await Promise.all([
          wallet.getMostRecentlySelectedAccount(),
          wallet.getSelectedChain(),
          api<{ genesisHash: string }>('/chain'),
          import('@concordium/web-sdk/types/AccountAddress'),
        ]);
        if (!chain || !config.genesisHash)
          throw Error('Wallet network information is unavailable. Try again.');
        if (
          current &&
          (!account ||
            !address.isAlias(
              address.fromBase58(account),
              address.fromBase58(actor.slice('wallet:testnet:'.length)),
            ) ||
            chain.toLowerCase() !== config.genesisHash.toLowerCase())
        )
          await invalidate();
        else if (current) setWalletCheck({ actor });
      } catch (e) {
        if (current) {
          setWalletCheck({
            actor,
            error: message(e) || 'Wallet verification is unavailable. Try again.',
          });
        }
      }
    }
    void watch();
    return () => {
      current = false;
      cleanup();
    };
  }, [walletActor, walletAttempt]);
  const checked = walletCheck?.actor === walletActor ? walletCheck : undefined;
  return {
    session: walletActor && (!checked || checked.error) ? undefined : session,
    error: error || checked?.error || '',
    refresh: () => {
      if (checked?.error) {
        setWalletCheck(undefined);
        setWalletAttempt((attempt) => attempt + 1);
      }
      return refresh();
    },
    refreshProfile,
    accept,
  };
}
export function AccountDialog({
  session,
  sessionError,
  retry,
  done,
  onClose,
}: {
  session?: Session;
  sessionError: string;
  retry: () => void;
  done: (data: Session) => void;
  onClose: () => void;
}) {
  const [busy, setBusy] = useState('');
  const [error, setError] = useState('');
  const active = useRef(true);
  const account = walletAddress(session?.actor?.id);
  useEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
    };
  }, []);
  async function handle(id: string) {
    if (busy) return;
    setBusy(id);
    setError('');
    try {
      let data: Session;
      if (id === 'out')
        data = await api<Session>(
          '/session',
          { method: 'DELETE' },
          session?.actor?.id,
        );
      else if (id === 'wallet') {
        const wallet = await provider();
        const accounts = await wallet.requestAccounts();
        const mostRecent = await wallet.getMostRecentlySelectedAccount();
        const account =
          mostRecent && accounts.includes(mostRecent)
            ? mostRecent
            : accounts[0];
        if (!account) throw Error('Choose an account in your browser wallet.');
        const challenge = await api<{
          challenge: string;
          message: string;
          genesisHash: string;
        }>('/session/challenge', {
          method: 'POST',
          body: JSON.stringify({ account }),
        });
        if ((await wallet.getSelectedChain()) !== challenge.genesisHash)
          throw Error('Switch Concordium Wallet to Testnet and try again.');
        const signature = await wallet.signMessage(account, challenge.message);
        if (
          (await wallet.getSelectedChain()) !== challenge.genesisHash ||
          (await wallet.getMostRecentlySelectedAccount()) !== account
        )
          throw Error(
            'The wallet account or network changed. Start sign-in again.',
          );
        data = await api<Session>('/session/verify', {
          method: 'POST',
          body: JSON.stringify({ challenge: challenge.challenge, signature }),
        });
      } else
        data = await api<Session>('/session/local', {
          method: 'POST',
          body: JSON.stringify({ id }),
        });
      if (active.current) done(data);
    } catch (err) {
      if (active.current) setError(message(err));
    } finally {
      if (active.current) setBusy('');
    }
  }
  return (
    <Dialog
      title={session?.actor ? 'Workspace account' : 'Open your workspace'}
      onClose={() => {
        if (!busy) onClose();
      }}
    >
      {sessionError ? (
        <ErrorBox retry={retry}>{sessionError}</ErrorBox>
      ) : !session ? (
        <Loading />
      ) : (
        <>
          {session.localPersonas.length > 0 && (
            <>
              <p className="muted">
                Choose a synthetic local account. Each account has its own
                briefs, offers and proposals.
              </p>
              <div className="persona-list">
                {session.localPersonas.map((a) => (
                  <button
                    type="button"
                    className="persona"
                    aria-current={
                      session.actor?.id === a.id ? 'true' : undefined
                    }
                    key={a.id}
                    disabled={!!busy}
                    onClick={() => handle(a.id)}
                  >
                    <Avatar name={a.name} src={a.avatarUrl} small />
                    <span>
                      <strong>{a.name}</strong>
                      <small>
                        {a.id === 'local:client'
                          ? 'Client'
                          : a.id === 'local:observer'
                            ? 'Observer'
                            : 'Specialist'}
                      </small>
                    </span>
                    {session.actor?.id === a.id ? (
                      <Check size={16} />
                    ) : (
                      <ArrowRight size={16} />
                    )}
                  </button>
                ))}
              </div>
            </>
          )}
          {session.walletNetwork && (
            <>
              {account ? (
                <p className="muted">
                  Signed in with Testnet account <code className="wallet-address">{account}</code>.
                </p>
              ) : (
                <p className="muted">
                  Sign a Testnet account message in Concordium Wallet to open your
                  private workspace.
                </p>
              )}
              <button
                className="button primary"
                disabled={!!busy}
                onClick={() => handle('wallet')}
              >
                <Wallet size={17} />
                {busy === 'wallet'
                  ? 'Waiting for wallet…'
                  : account ? 'Reconnect wallet' : 'Sign in with Concordium Wallet'}
              </button>
            </>
          )}
          {!session.walletNetwork && !session.localPersonas.length && (
            <p>
              Workspace sign-in is unavailable in this deployment. You can
              browse published services in the directory.
            </p>
          )}
          {account && !busy && (
            <a
              className="text-link spaced"
              href={accountPath(account)}
              onClick={(event) => {
                if (!(event.altKey || event.ctrlKey || event.metaKey || event.shiftKey)) onClose();
              }}
            >
              View public account <ArrowRight size={16} />
            </a>
          )}
          {session.actor && (
            <button
              className="button secondary spaced"
              onClick={() => handle('out')}
              disabled={!!busy}
            >
              <LogOut size={16} />
              Sign out
            </button>
          )}
          {error && <ErrorBox>{error}</ErrorBox>}
        </>
      )}
    </Dialog>
  );
}
