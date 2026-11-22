import { readFileSync } from 'node:fs';
import { defineConfig } from 'vite';
import { getUpdateContractParameterSchema } from '@concordium/web-sdk/schema';
import { ContractName, EntrypointName } from '@concordium/web-sdk/types';

const moduleSchema = readFileSync(new URL('../../target/concordium/marketplace.schema.bin', import.meta.url));
const confirmSchema = getUpdateContractParameterSchema(
  Uint8Array.from(moduleSchema).buffer,
  ContractName.fromString('marketplace'), EntrypointName.fromString('confirmRequest'),
);

export default defineConfig({
  define: { __CONFIRM_SCHEMA__: JSON.stringify(Buffer.from(confirmSchema).toString('base64')) },
  server: { host: '127.0.0.1', proxy: { '/v1': 'http://127.0.0.1:8080' } },
});
