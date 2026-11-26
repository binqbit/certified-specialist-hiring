-- Store a finite diagnostic code. Model responses and participant data stay out of diagnostics.
ALTER TABLE public.proposal_research ADD COLUMN reason text CHECK (reason IN (
    'inputsChanged', 'eligibilityChanged', 'modelUnavailable', 'providerRejected',
    'invalidModelOutput', 'invalidEvidence', 'providerUnavailable', 'contextUnavailable',
    'workerInterrupted', 'inputTooLarge'
));
