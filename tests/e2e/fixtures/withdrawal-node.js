// Installed in the browser by Playwright. Only read-only wallet RPCs have responses.
export function installWithdrawalNode(snapshot) {
  const hash = (hex) => ({ value: Uint8Array.from(hex.match(/../g), (b) => parseInt(b, 16)) });
  const genesis = hash(snapshot.genesisHash),
    block = hash(snapshot.block);
  const count = { value: 1n },
    threshold = { value: 1 };
  const fraction = { partsPerHundredThousand: 0 };
  const rate = { value: { numerator: 1n, denominator: 1n } };
  const keys = { keys: [], threshold };
  const access = { accessPublicKeys: [], accessThreshold: threshold };
  const authorizations = Object.fromEntries(
    [
      'addIdentityProvider',
      'addAnonymityRevoker',
      'emergency',
      'parameterConsensus',
      'parameterEuroPerEnergy',
      'parameterFoundationAccount',
      'parameterMicroCCDPerEuro',
      'parameterGasRewards',
      'parameterMintDistribution',
      'parameterTransactionFeeDistribution',
      'poolParameters',
      'protocol',
    ].map((field) => [field, access]),
  );
  window.fixtureWithdrawalAmount = snapshot.claimable;
  const responses = {
    GetConsensusInfo: () => ({
      bestBlock: block,
      genesisBlock: genesis,
      currentEraGenesisBlock: genesis,
      lastFinalizedBlock: block,
      epochDuration: count,
      bestBlockHeight: count,
      lastFinalizedBlockHeight: count,
      genesisTime: count,
      currentEraGenesisTime: count,
      genesisIndex: threshold,
      protocolVersion: 5,
      currentTimeoutDuration: count,
      currentRound: count,
      currentEpoch: count,
      triggerBlockTime: count,
    }),
    GetInstanceInfo: () => ({
      version: {
        oneofKind: 'v1',
        v1: {
          amount: count,
          sourceModule: hash(snapshot.marketplaceModule),
          owner: genesis,
          methods: [],
          name: { value: 'init_marketplace' },
        },
      },
    }),
    InvokeInstance: (input) => ({
      result: {
        oneofKind: 'success',
        success: {
          usedEnergy: { value: 1803n },
          effects: [
            {
              element: {
                oneofKind: 'transferred',
                transferred: {
                  sender: input.instance,
                  receiver: input.invoker.type.account,
                  amount: { value: BigInt(window.fixtureWithdrawalAmount) },
                },
              },
            },
          ],
        },
      },
    }),
    GetAccountInfo: (input) => {
      const address = input.accountIdentifier.accountIdentifierInput.address;
      const date = { year: 2026, month: 11 };
      return {
        address,
        sequenceNumber: count,
        index: count,
        amount: count,
        availableBalance: count,
        threshold,
        encryptionKey: address,
        encryptedBalance: { selfAmount: address, startIndex: 0n, incomingAmounts: [] },
        schedule: { total: count, schedules: [] },
        creds: {
          0: {
            credentialValues: {
              oneofKind: 'initial',
              initial: {
                keys: { threshold, keys: {} },
                credId: address,
                ipId: threshold,
                policy: { createdAt: date, validTo: date, attributes: {} },
              },
            },
          },
        },
      };
    },
    GetBlockChainParameters: () => ({
      parameters: {
        oneofKind: 'v0',
        v0: {
          euroPerEnergy: rate,
          microCcdPerEuro: rate,
          foundationAccount: genesis,
          accountCreationLimit: threshold,
          level1Keys: keys,
          rootKeys: keys,
          level2Keys: { ...authorizations, keys: [] },
          transactionFeeDistribution: { baker: fraction, gasAccount: fraction },
          electionDifficulty: { value: fraction },
          bakerCooldownEpochs: count,
          minimumThresholdForBaking: count,
          gasRewards: {
            baker: fraction,
            finalizationProof: fraction,
            accountCreation: fraction,
            chainUpdate: fraction,
          },
          mintDistribution: {
            bakingReward: fraction,
            finalizationReward: fraction,
            mintPerSlot: { mantissa: 0, exponent: 0 },
          },
        },
      },
    }),
  };
  Object.defineProperty(window.concordium, 'grpcTransport', {
    value: {
      mergeOptions: () => ({}),
      unary(method, input) {
        return { response: Promise.resolve(method.O.create(responses[method.name](input))) };
      },
    },
  });
}
