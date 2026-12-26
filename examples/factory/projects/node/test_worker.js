const test = require('node:test');
const assert = require('node:assert/strict');
const total = require('./worker.js');

test('includes refunds', () => assert.equal(total('25 -3'), 22));
