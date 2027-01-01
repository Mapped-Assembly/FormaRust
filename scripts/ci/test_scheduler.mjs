// Evaluate the exact workflow expressions with GitHub's parser. The inventory
// check runs first, so this tests the YAML in the same checkout.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { Parser, Lexer, Evaluator, data } from '@actions/expressions';

const { workflows } = JSON.parse(readFileSync(new URL('./baseline.json', import.meta.url)));
const groups = new Set();
let shared = 0;

function policy(rules, event, id, options = {}) {
  const github = {
    event_name: event, run_id: String(id), run_attempt: options.attempt ?? '1',
    ref_type: options.type ?? 'branch', ref_name: options.branch ?? 'topic',
    ref_protected: options.protected ?? false,
    event: {number: event === 'pull_request' ? options.pr ?? 6 : null, repository: {default_branch: 'main'}}
  };
  const needs = {overlap: {result: options.result ?? 'success', outputs: {push: options.match ?? ''}}};
  const vars = {FORMA_CI_FULL: options.full ? 'true' : ''};
  const context = JSON.parse(JSON.stringify({github, needs, vars}), data.reviver);
  function expand(value) {
    return value.replace(/\$\{\{([\s\S]*?)\}\}/g, (_, source) => {
      const tokens = new Lexer(source).lex().tokens;
      const expression = new Parser(tokens, ['github', 'needs', 'vars'], []).parse();
      return new Evaluator(expression, context).evaluate().coerceString();
    }).toLowerCase();
  }
  return {key: expand(rules.group), cancel: expand(rules['cancel-in-progress']) === 'true'};
}

for (const workflow of Object.values(workflows)) {
  if (!('pull_request' in workflow.on)) continue;
  const rule = workflow.concurrency;
  const first = policy(rule, 'pull_request', 10);
  const update = policy(rule, 'pull_request', 11);
  assert.equal(update.key, first.key);
  assert(update.cancel);
  assert(!groups.has(first.key));
  groups.add(first.key);
  assert.notEqual(first.key, policy(rule, 'pull_request', 12, {pr: 7}).key);
  for (const option of [{attempt: '2'}, {full: true}]) {
    const isolated = policy(rule, 'pull_request', 10, option);
    assert.notEqual(isolated.key, first.key);
    assert(!isolated.cancel);
  }
  for (const event of ['push', 'schedule', 'workflow_dispatch', 'release']) {
    const direct = policy(rule, event, 13);
    assert(!direct.cancel);
    assert.notEqual(direct.key, policy(rule, event, 14).key);
    assert.notEqual(direct.key, first.key);
  }

  for (const job of Object.values(workflow.jobs)) {
    if (!job.concurrency) continue;
    shared++;
    const jobRule = job.concurrency;
    const push = policy(jobRule, 'push', 20);
    const owner = policy(jobRule, 'pull_request', 21, {match: '20'});
    assert.equal(push.key, owner.key);
    assert(owner.cancel && !push.cancel);
    for (const options of [{branch:'dev'}, {branch:'main'}, {branch:'release/v1'},
                           {type:'tag'}, {protected:true}, {attempt:'2'}, {full:true}]) {
      assert.notEqual(policy(jobRule, 'push', 20, options).key, owner.key);
    }
    for (const options of [{}, {match:'19'}, {match:'20', result:'failure'},
                           {match:'20', attempt:'2'}, {match:'20', full:true}]) {
      assert.notEqual(policy(jobRule, 'pull_request', 21, options).key, push.key);
    }
  }
}
assert.equal(groups.size, 18);
assert.equal(shared, 3);
console.log('Verified PR isolation for all 18 workflows and all 3 shared job groups.');
