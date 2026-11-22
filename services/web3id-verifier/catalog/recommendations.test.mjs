import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { test } from 'node:test';

const catalog = JSON.parse(await readFile(new URL('./recommendations.json', import.meta.url)));
const knownSources = new Map([
  ['CLF-C02', ['docs.aws.amazon.com', 'aws.amazon.com']],
  ['AZ-900', ['learn.microsoft.com', 'learn.microsoft.com']],
  ['CKA', ['training.linuxfoundation.org', 'training.linuxfoundation.org']],
  ['PSM I', ['www.scrum.org', 'www.scrum.org']],
]);

test('default specialties and programme identifiers are unambiguous and lead to issuer resources', () => {
  assert.equal(catalog.schemaVersion, 1);
  const specialties = new Set();
  const covered = new Set();
  for (const specialty of catalog.specialties) {
    assert.match(specialty.id, /^[a-z0-9]+(-[a-z0-9]+)*$/);
    assert(!specialties.has(specialty.id));
    specialties.add(specialty.id);
    assert(specialty.title.trim() && specialty.recommendations.length > 0);
    const programmeIds = new Set();
    for (const entry of specialty.recommendations) {
      assert(entry.title.trim() && entry.issuer.trim() && entry.rationale.trim());
      assert(['exam', 'certification'].includes(entry.programmeIdKind));
      assert(!programmeIds.has(entry.programmeId));
      programmeIds.add(entry.programmeId);
      const sources = [entry.sourceUrl, entry.verificationUrl].map(value => new URL(value));
      for (const url of sources) {
        assert.equal(url.protocol, 'https:');
        assert.equal(url.username + url.password, '');
      }
      const expected = knownSources.get(entry.programmeId);
      if (expected) {
        assert.deepEqual(sources.map(url => url.hostname), expected);
        covered.add(entry.programmeId);
      }
    }
  }
  assert.deepEqual(covered, new Set(knownSources.keys()));
});

test('externally verified programmes do not advertise an unsupported Web3 ID policy', () => {
  for (const entry of catalog.specialties.flatMap(s => s.recommendations)) {
    assert(Array.isArray(entry.policyPins));
    const pins = new Set();
    for (const { genesisHash, policyId } of entry.policyPins) {
      assert.match(genesisHash, /^[0-9a-f]{64}$/);
      assert.match(policyId, /^[0-9a-f]{64}$/);
      const key = genesisHash + policyId;
      assert(!pins.has(key));
      pins.add(key);
    }
    if (knownSources.has(entry.programmeId)) assert.deepEqual(entry.policyPins, []);
  }
});
