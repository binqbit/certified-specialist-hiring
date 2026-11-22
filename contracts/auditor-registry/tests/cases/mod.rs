use super::*;

// The test engine supplies the immediate contract sender separately from the
// account paying the transaction fee. Each consumer here is an initialized instance.
impl Registry {
    fn consumer(&mut self) -> ContractAddress {
        let module = self.chain.contracts[&self.address].module_reference;
        init_registry(&mut self.chain, module)
    }

    fn call_as_consumer(
        &mut self,
        consumer: ContractAddress,
        entrypoint: &str,
        input: &impl Serial,
    ) -> Result<ContractInvokeSuccess, ContractInvokeError> {
        self.chain.contract_update(
            SIGNER,
            PUBLISHER,
            Address::Contract(consumer),
            Energy::from(500_000),
            self.payload(entrypoint, input),
        )
    }

    fn open(&mut self, consumer: ContractAddress, input: &OpenCase) -> CaseKey {
        let key: CaseKey = self
            .call_as_consumer(consumer, "openCase", input)
            .unwrap()
            .parse_return_value()
            .unwrap();
        assert_eq!(
            key,
            CaseKey {
                consumer,
                id: input.id
            }
        );
        key
    }

    fn case(&self, key: CaseKey) -> AuditCase {
        self.view::<Option<AuditCase>>("viewCase", &key)
            .unwrap()
            .unwrap()
    }

    fn verdict(&self, key: CaseKey) -> Option<AuditVerdict> {
        self.view("viewVerdict", &key).unwrap()
    }

    fn vote(
        &mut self,
        key: CaseKey,
        auditor: AccountAddress,
        round: ReviewRound,
        answer: AuditAnswer,
        report: u8,
    ) -> Result<ContractInvokeSuccess, ContractInvokeError> {
        self.update(
            auditor,
            "submitReview",
            &SubmitReview {
                key,
                round,
                answer,
                report: [report; 32],
            },
        )
    }

    fn fallback(
        &mut self,
        key: CaseKey,
        auditor: AccountAddress,
        decision: BinaryDecision,
        report: u8,
    ) -> Result<ContractInvokeSuccess, ContractInvokeError> {
        self.update(
            auditor,
            "submitFallback",
            &SubmitFallback {
                key,
                decision,
                report: [report; 32],
            },
        )
    }
}

fn request() -> OpenCase {
    OpenCase {
        id: [1; 32],
        subject: [2; 32],
        claimant: PUBLISHER,
        respondent: OTHER_PUBLISHER,
        windows: AuditWindows {
            response_ms: 100,
            first_ms: 200,
            repeat_ms: 300,
            fallback_ms: 400,
        },
        question: [3; 32],
        evidence: [4; 32],
        panel: AuditPanel {
            members: vec![AUDITOR_B, AUDITOR_A.get_alias_unchecked(8), AUDITOR_C],
            threshold: 2,
            fallback: FALLBACK,
        },
    }
}

fn advance(registry: &mut Registry, millis: u64) {
    registry
        .chain
        .tick_block_time(Duration::from_millis(millis))
        .unwrap();
}

fn report(
    registry: &Registry,
    key: CaseKey,
    round: ReviewRound,
    auditor: AccountAddress,
) -> Option<ReviewRecord> {
    registry
        .view(
            "viewReview",
            &ReviewKey {
                key,
                round,
                auditor,
            },
        )
        .unwrap()
}

mod procedure;
mod verdicts;
