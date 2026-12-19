// Run the actual 1.x scratch-selection effect, including the component-local
// pool filter and the "one read per set" rule. Only the reactive inputs and
// fresh usage requests are supplied by the test. No Svelte DOM is mounted.
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import { strict as assert } from 'node:assert';

const page = readFileSync(new URL('../../../src/routes/+page.svelte', import.meta.url), 'utf8');
const begin = page.indexOf('const balanceCandidates = $derived.by(');
const state = page.indexOf('const balanceSettled = new Set', begin);
const effect = page.indexOf('const draftFilled = $derived(', state);
const end = page.indexOf('function followBalance(', effect);
assert(begin > 0 && state > begin && effect > state && end > effect, '1.x balance effect moved');

const run = stripTypeScriptTypes(`
export function trace({steps,now},{balancedAccount}) {
  const Date={now:()=>now};
  const $derived=Object.assign(v=>v,{by:fn=>fn()});
  const $effect=fn=>fn(), untrack=fn=>fn();
  const loaded=true, active=false, draftBalanced=true, selectedLocation=undefined;
  ${page.slice(state, effect)}
  return steps.map(step=>{
    const {id:scratchId,settings:selectedSettings,candidates,excluded,
      picking:agentPickerOpen,filled,mentions:hasComposerMentions}=step;
    const prompt='', attachedImages=filled?[{}]:[];
    const byId=new Map(candidates.map(c=>[c.connectionId,c]));
    const workspace={preferences:{balanceAccounts:true},fleet:{
      connections:candidates.map(c=>({id:c.connectionId,accountId:c.connectionId}))
    }};
    const excludedConnections=()=>new Set(excluded);
    const locationConnections=()=>workspace.fleet.connections;
    const canChooseConnection=id=>byId.get(id).status!=='unavailable';
    const needsSignIn=id=>byId.get(id).status==='login';
    const connectionStatus=id=>{
      const auth=byId.get(id).status;
      return auth==='unknown'?undefined:{auth};
    }
    const canQueryConnection=id=>byId.get(id).readable;
    const usageKey=s=>s.connectionId,usageSnapshots={};
    const snapshotFor=(_,settings)=>byId.get(settings.connectionId).snapshot;
    const usageLoading=Object.fromEntries(candidates.map(c=>[c.connectionId,c.loading]));
    const usageErrors=Object.fromEntries(candidates.map(c=>[c.connectionId,c.failed]));
    const read=[];
    const refreshUsage=s=>read.push(s.connectionId);
    const accountActivity=()=>byId;
    let settingsRevision=0,draftSettings=selectedSettings;
    if (step.afresh) balanceAfresh();
    ${page.slice(begin, state)}
    ${page.slice(effect, end)}
    return {pool:balanceCandidates.map(c=>c.id),
      waiting:balanceReadings().some(r=>r.waiting),
      read,settled:balanceSettled.has(scratchId),
      choice:settingsRevision?draftSettings.connectionId:null};
  });
}
`);
const { trace } = await import(
  'data:text/javascript;base64,' + Buffer.from(run).toString('base64')
);
export default trace;
