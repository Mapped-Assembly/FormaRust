// Evaluate the exact workflow expressions with GitHub's parser. The inventory
// check runs first, so this tests the YAML in the same checkout.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { Parser, Lexer, Evaluator, data } from '@actions/expressions';

const { workflows } = JSON.parse(readFileSync(new URL('./baseline.json', import.meta.url)));
const groups = new Set();

function evaluator(event, id, options = {}) {
  const github = {
    event_name: event, run_id: String(id), run_attempt: options.attempt ?? '1',
    ref_type: options.type ?? 'branch', ref_name: options.branch ?? 'topic',
    ref_protected: options.protected ?? false, repository: 'org/repo',
    event: {
      number: event === 'pull_request' ? options.pr ?? 6 : null,
      repository: {default_branch: options.defaultBranch ?? 'main', fork: false},
      pull_request: event === 'pull_request' ? {
        head: {repo: {full_name: options.fork ? 'other/repo' : 'org/repo', fork: !!options.fork}}
      } : null
    }
  };
  const needs = {overlap: {result: options.result ?? 'success', outputs: {pr_run: options.match ?? ''}}};
  const vars = {FORMA_CI_FULL: options.full ? 'true' : ''};
  const context = JSON.parse(JSON.stringify({github, needs, vars}), data.reviver);
  const cancelled = {
    name: 'cancelled', minArgs: 0, maxArgs: 0,
    call: () => new data.BooleanData(options.cancelled ?? false)
  };
  return source => {
    const tokens = new Lexer(source).lex().tokens;
    const expression = new Parser(tokens, ['github', 'needs', 'vars'], [cancelled]).parse();
    return new Evaluator(expression, context, new Map([['cancelled', cancelled]])).evaluate().coerceString();
  };
}

function policy(rules, event, id, options = {}) {
  const evaluate = evaluator(event, id, options);
  function expand(value) {
    return value.replace(/\$\{\{([\s\S]*?)\}\}/g, (_, source) => evaluate(source)).toLowerCase();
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
}
assert.equal(groups.size, 18);

for (const [slug, name] of [['ci', 'validate'], ['execution', 'physics'], ['openforma-adapter', 'authoring']]) {
  const {jobs} = workflows[`.github/workflows/${slug}.yml`];
  const job = jobs[name];
  assert.deepEqual(job.needs, ['overlap']);
  assert.equal(job.concurrency, undefined);

  function check(event, options, probe, run) {
    const evaluate = evaluator(event, 20, {result: probe ? 'success' : 'skipped', ...options});
    const label = `${slug} ${event} ${JSON.stringify(options)}`;
    assert.equal(evaluate(jobs.overlap.if), String(probe), `${label} overlap`);
    assert.equal(evaluate(job.if), String(run), `${label} ${name}`);
  }

  // A positive match can suppress only the duplicate push, never a PR or a retry.
  check('push', {match: '21'}, true, false);
  check('push', {}, true, true);
  check('push', {result: 'failure', match: '21'}, true, true);
  check('push', {result: 'skipped', match: '21'}, true, true);
  for (const options of [{branch: 'dev'}, {branch: 'main'}, {branch: 'release/v1'},
                         {defaultBranch: 'topic'}, {type: 'tag'}, {protected: true},
                         {attempt: '2'}, {full: true}]) {
    check('push', options, false, true);
  }
  for (const options of [{}, {fork: true}, {attempt: '2'}, {full: true}]) {
    check('pull_request', options, false, true);
  }
  // A job rerun can retain the first attempt's successful probe output.
  check('push', {attempt: '2', result: 'success', match: '21'}, false, true);
  check('push', {full: true, result: 'success', match: '21'}, false, true);
  check('pull_request', {result: 'success', match: '21'}, false, true);
  check('pull_request', {cancelled: true}, false, false);
}
console.log('Verified PR isolation for all 18 workflows and the 3 duplicate push checks.');
