import contact from './contact.json' with { type: 'json' };

export const documents = {
  'how-it-works': {
    title: 'How Certified works',
    intro: 'Find a specialist, check the evidence behind their qualifications and agree a fixed price for the work.',
    sections: [
      {
        id: 'find', title: 'Find a specialist',
        text: [
          'Browse published services by specialty, hourly rate or issuer. Each offer describes the work and links to the qualifications the specialist chose to list.',
          'Open the issuer’s source to see who awarded a qualification and what it covers. The qualification guide suggests programmes to explore. You choose which issuers and qualifications you trust for your brief.',
        ],
        links: [['/', 'Browse specialists'], ['/guide', 'Open the qualification guide']],
      },
      {
        id: 'brief', title: 'Share a brief',
        text: [
          'Write down the outcome you need, how you will accept it and the deadline. Save a private budget, then choose a specialist. Before you share, the workspace shows exactly which details the specialist will receive.',
          'The invitation includes a snapshot of the brief, the offer and any required qualification. The specialist sees the shared scope and requirements. The invitation excludes your private budget.',
        ],
      },
      {
        id: 'agree', title: 'Review the quote together',
        text: [
          'Each party can inspect the evidence and unknowns in their private assessment. Use the shared conversation to clarify the scope. You can answer questions yourself or give your agent permission to help.',
          'A quote sets the fixed price, effort and deadline. Sending a quote yourself as the specialist records your approval. An agent’s quote needs both owners to approve it. A revision needs fresh approvals before the client can fund the booking.',
        ],
      },
      {
        id: 'book', title: 'Book with a wallet',
        text: [
          'On a configured Concordium Testnet deployment, the client reviews the work price, separate dispute deposits, auditor panel and deadlines before approving funding in their wallet. A specialist can then present the required Web3 ID proof and approve the confirmation transaction.',
          'Confirmation reserves the hours and the specialist’s deposit together. In the local workspace, the sample accounts let you try discovery and negotiation with synthetic data. Anyone with access to that workspace can select those accounts.',
        ],
      },
      {
        id: 'delivery', title: 'Review delivery and changes',
        text: [
          'For a work-enabled booking, open Work and review from the proposal. Once access to the delivery is recorded, check that version against the acceptance criteria. You can accept the work or request an available included correction.',
          'If the specialist proposes extra work, review the added time, price and deadline. The current agreement stays in force until the client approves the change and funds any surcharge.',
        ],
      },
      {
        id: 'dispute', title: 'Resolve a dispute and withdraw',
        text: [
          'A claim identifies the issue and supporting evidence. The other party can respond. Assigned reviewers open Audit cases in their workspace, examine the question and submit their own reports. The agreed rules determine whether another review round is needed.',
          'When the work closes, open Work and review to see any credit available to your account. Review the withdrawal and its network fee before signing. For help with a booking or listing, contact the operator.',
        ],
        email: true,
      },
    ],
  },
  privacy: {
    title: 'Privacy policy',
    intro: `${contact.name} operates Certified Specialist Hiring. This policy explains what the service stores, who can see it and what you can change.`,
    updated: '2026-11-24',
    sections: [
      {
        id: 'directory', title: 'Your public listing',
        text: [
          'When you publish an offer, directory visitors can see your account identifier, display name, service description, rate, and the qualifications and portfolio sources you list, including any project role, contribution, excerpt or public record you attach. Anyone with your Concordium address can open your public account page to see your published offers and any profile photo you upload. The photo is public even if you have no published offers. Use a photo you have permission to share.',
          'The service crops your photo to a 256 × 256 thumbnail, strips the original metadata and stores the thumbnail in its database. Replacing or removing it retires its previous address on this service.',
        ],
      },
      {
        id: 'workspace', title: 'Briefs, budgets and proposals',
        text: [
          'The workspace stores drafts, budgets, invitations, quotes and agreement revisions in PostgreSQL. A saved brief and its budget are private to the client in the application. Sharing a brief gives the selected specialist its scope, acceptance criteria, deadline and selected qualification, plus the project sources you approved for sharing. Your budget stays private.',
          'The parties can read their shared proposal and earlier quotes. Editing a listing or brief does not rewrite snapshots already shared. The operator manages the database and its backups. Use synthetic information in a local workspace, where people can switch between sample accounts.',
        ],
      },
      {
        id: 'negotiation', title: 'Negotiation settings and agent activity',
        text: [
          'For each proposal, both parties can save a private price range, maximum effort and latest delivery date. The workspace records changes to those limits and when each person grants, revokes or lets permission expire for offers and clarifications.',
          'When you request an AI draft, OpenAI receives the task description you enter. Candidate search sends excerpts from your brief and selected facts about up to eight matching offers from the directory. Enabling AI negotiation sends your role, the shared scope and terms, and your own relevant limits to OpenAI. Include only information you intend to send. The worker requests responses with storage disabled. Your draft, recommendations and explanations are visible to you in the workspace.',
          'When you check a public link, the server requests the selected page or GitHub record. The destination receives the request from our server. The workspace stores the public page title, address and a short excerpt or the GitHub metadata, along with the check time. You choose whether to include the result with an offer or a shared brief.',
          'An optional AI research request on a proposal sends the reviewed scope, selected evidence excerpts and findings for your role to OpenAI. Your private report belongs to your account. Questions and answers that you choose to share, including their notes and links, become visible to the other participant.',
          'Each participant can see their own agent activity, including private drafts, requests for their review, proposed terms and the recorded outcome. When a quote is published, both participants can read its price, effort and deadline alongside the shared scope and acceptance criteria. Each owner’s limits, drafts and pending decisions stay private in the application.',
          'The workspace keeps these records after permission expires or is revoked. Earlier quotes remain available in the shared proposal.',
        ],
      },
      {
        id: 'wallet', title: 'Wallets, issuers and public records',
        text: [
          'To sign in with a wallet, you share your account address and sign a short-lived challenge. The service checks the signature against your public account keys. Your private keys and recovery phrase stay with you.',
          'If you choose to prove a qualification, your wallet shows the disclosure request. The configured Web3 ID verifier receives the presentation, including the qualification code and the account-binding attributes, and checks it using issuer and chain data. The marketplace checks the registered credential status when confirming the booking.',
          'For a booking or work transaction, the service keeps an account-scoped record of the action, amount, parameter digest, any requested overtime and the transaction result when known. You can return to this record from another device after signing in with the same account.',
          'Submitting a transaction publishes its parameters and result on Concordium. Account addresses, booking commitments, amounts and credential holder or registry identifiers can be visible and can link activity across bookings. A public blockchain keeps its finalized history.',
        ],
      },
      {
        id: 'work', title: 'Private work and dispute evidence',
        text: [
          'The service stores uploaded work, change documents and dispute materials in private object storage. The booking participants can retrieve them. Assigned reviewers get access to the materials referenced by their case.',
          'The service checks the complete file before signing an access receipt. This records that the version was available to the client. The client decides whether to accept its contents.',
          'The workspace retains the file and its upload record so the parties can review the agreement and resolve disputes. Contact the operator about an access or removal request.',
        ],
      },
      {
        id: 'browser', title: 'Cookies and browser storage',
        text: [
          'An essential, HTTP-only cookie identifies your signed-in session for up to eight hours. Wallet sign-in also uses a cookie with a five-minute lifetime to bind the challenge to your browser. Signing out revokes the current session.',
          'During wallet operations your browser can store a pending transaction reference and action details so you can check the result after an interruption. Clearing browser storage removes the local copy. A transaction hash that has reached the server remains in your booking history, and a submitted transaction continues on Concordium.',
          'This application does not use advertising cookies, Google Analytics or Google sign-in. Links to issuers and other external services open sites covered by their own privacy policies.',
        ],
      },
      {
        id: 'control', title: 'Manage your information',
        text: [
          'You can edit or unpublish your offers and remove your profile photo in My workspace. Workspace records persist after sign-out. The application has no automatic expiry for briefs, shared proposals or quote history. Database backups can retain earlier copies.',
          'When you email support, the operator receives your email address and message through Gmail and uses them to handle your request.',
          'To ask about access, correction or removal of information in this workspace, email the operator and identify the affected listing or record. Keep private documents, wallet keys and recovery phrases out of your initial message.',
        ],
        email: true,
      },
    ],
  },
  terms: {
    title: 'Terms of use',
    intro: `${contact.name} provides Certified Specialist Hiring for publishing services, exchanging proposals and preparing bookings. These terms apply when you use the service.`,
    updated: '2026-11-24',
    sections: [
      {
        id: 'use', title: 'Using the workspace',
        text: [
          'Use an account you control and publish material you are entitled to share. Keep descriptions, prices and qualification claims accurate. Do not impersonate another person, publish their private information, or attempt to access another participant’s workspace.',
          'Local sample accounts are shared identities for trying the service. Keep real client material and personal records out of these accounts.',
        ],
      },
      {
        id: 'qualifications', title: 'Evaluating qualifications',
        text: [
          'A specialist chooses which qualifications to list and supplies their sources. An issuer is responsible for the credential it awards. A client chooses which evidence fits the work and which issuers to trust.',
          'A successful credential check establishes the requested qualification and its status for that booking. It does not establish the quality of a future deliverable.',
        ],
      },
      {
        id: 'agreements', title: 'Quotes and agreements',
        text: [
          'Clients and specialists define the scope, acceptance criteria, fixed price and deadline in their proposal. Review the latest quote before agreeing. The workspace records the accepted revision, and earlier versions remain available to the parties.',
          'Agreement in the workspace and funding in a wallet are separate actions. On deployments with booking enabled, read the price, network fees, deposits, review rules and deadlines before you sign. Check the finalized result after an interrupted submission.',
        ],
      },
      {
        id: 'availability', title: 'Testnet and settlement',
        text: [
          'The wallet integration currently targets Concordium Testnet. Use test funds. For a work-enabled booking, the funded terms set the delivery and review rules. Acceptance, a jointly approved settlement or a final audit decision determines each recipient’s credit. The recipient then withdraws it in Wallet.',
          'Auditors work under the panel and review rules attached to a booking. A contract verdict and a transfer of funds are separate events. For questions about a particular agreement, start with its recorded terms.',
        ],
        email: true,
      },
    ],
  },
};
