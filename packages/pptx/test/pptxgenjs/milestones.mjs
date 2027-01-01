// ADR-0037 § Conformance "Score": the milestone of one recorded feature. Shared by
// scoreboard.mjs and the generated cases (cases/index.mjs), which derive the M2
// options from it.
import { contracts, milestones } from '../../pptxgenjs-option-contracts.mjs';

// An exact entry of `milestones`, else a key of a contract, whose milestone is
// that of the longest listed prefix (M1 when none), else unsupported (null).
export function milestoneOf(feature) {
  if (milestones[feature]) return milestones[feature];
  const dot = feature.lastIndexOf('.');
  const contract = feature.slice(0, dot);
  if (dot < 0 || !contracts[contract]?.includes(feature.slice(dot + 1))) return null;
  for (let prefix = contract; prefix; prefix = prefix.slice(0, Math.max(prefix.lastIndexOf('.'), 0))) {
    if (milestones[prefix]) return milestones[prefix];
  }
  return 'M1';
}

// Every `contract.key` of the contract with milestone `m`.
export const optionsOf = m => Object.entries(contracts)
  .flatMap(([api, keys]) => keys.map(key => `${api}.${key}`)).filter(f => milestoneOf(f) === m);
