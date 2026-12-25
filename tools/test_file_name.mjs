// A saved thing is written over only after a question, or not at all: names as the disk sees them.
import assert from 'node:assert/strict';
import { fileKey, writtenOver } from '../web/js/file_name.js';

const there = ['btn vs bb', '가나다', 'Ångström'];
assert.equal(writtenOver(there, 'BTN vs BB'), 'btn vs bb', 'one file on Windows and on a Mac');
assert.equal(writtenOver(there, 'btn vs bb'), 'btn vs bb');
assert.equal(writtenOver(there, 'btn vs bb 2'), undefined);
// a name typed on a Mac can come with its accents or its Korean letters in parts
assert.equal(writtenOver(there, '가나다'.normalize('NFD')), '가나다');
assert.equal(writtenOver(there, 'ÅNGSTRÖM'.normalize('NFD')), 'Ångström');
assert.equal(writtenOver(there, '라마바'), undefined);
assert.notEqual(fileKey('a'), fileKey('b'));

console.log('file name: ok');
