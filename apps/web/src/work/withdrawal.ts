import { AccountAddress, BlockHash, Parameter } from '@concordium/web-sdk/types';
import { formatCCD } from 'qualified-booking-wallet/src/booking.ts';
import { estimateWithdrawal, WithdrawalChanged } from 'qualified-booking-wallet/src/withdrawal.ts';
import type { Actor } from '../accounts/model';
import { connection } from '../wallet/transactions';
import { bytes, type Action, type Work } from './model';
import { workSchema } from './transaction';

export async function reviewWithdrawal(work: Work, actor: Actor): Promise<Action> {
  const args = bytes(work.requestId);
  const parameter = Parameter.fromBase64SchemaType(workSchema(work, 'withdraw'), args);
  const recipient = actor.id.replace(/^wallet:testnet:/, '');
  const gross = BigInt(work.claimable);
  const details: Action['details'] = [
    ['Gross withdrawal', formatCCD(work.claimable)],
    ['Recipient', recipient],
  ];
  const block = BlockHash.fromHexString(work.block);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let feeNote: string;
  try {
    const quote = connection(work, actor, block).then(({ client, account, address }) =>
      estimateWithdrawal(client, block, address, AccountAddress.fromBase58(account), parameter, gross),
    );
    const { fee, net, signatures } = await Promise.race([
      quote,
      new Promise<never>((_, reject) => {
        timer = setTimeout(() => reject(Error('Wallet node timed out.')), 8000);
      }),
    ]);
    const netText = net < 0n ? '−' + formatCCD((-net).toString()) : formatCCD(net.toString());
    details.push(
      ['Estimated withdrawal fee', formatCCD(fee.toString())],
      ['Estimated wallet balance change', netText],
    );
    const consequence =
      net < 0n
        ? 'The network fee exceeds your withdrawal. You can leave this credit in the contract. '
        : net === 0n
          ? 'The network fee uses the entire withdrawal. '
          : '';
    feeNote =
      consequence +
      'Based on finalized network rates and the account minimum of ' +
      signatures +
      (signatures === 1 ? ' signature.' : ' signatures.') +
      ' Check the fee shown in Wallet.';
  } catch (error) {
    if (error instanceof WithdrawalChanged) throw error;
    feeNote =
      'Withdrawal fee and net balance change are unavailable. Compare the gross withdrawal with the fee in Wallet before signing.';
  } finally {
    clearTimeout(timer);
  }
  return { method: 'withdraw', args, title: 'Withdraw your balance', details, feeNote };
}
