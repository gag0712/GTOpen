// Names of saved things, as the disk sees them.

/** Windows and macOS take two names that differ only in upper and lower case
 *  (or in how an accent is written) for one file. */
export const fileKey = name => String(name).normalize('NFC').toLowerCase();

/** The one of `names` that a file called `name` would be written over. */
export const writtenOver = (names, name) => names.find(n => fileKey(n) === fileKey(name));
