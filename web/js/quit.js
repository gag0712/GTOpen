// QUIT, only in an installed GTOpen (the Mac app, the Windows setup). Its
// program runs without a window, so this button is the way to end it. A
// checkout's server says nothing of `packaged` or says false, and the button
// stays hidden there.

export const QUIT_ASK = 'Quit GTOpen?\n\nSolves and games you have not saved are lost.';

/** The page that is left when the server has ended. */
export const GOODBYE = '<!doctype html><meta charset="utf-8"><title>GTOpen has quit</title>' +
  '<body style="background:#141414;color:#e6e6e6;font:16px system-ui,sans-serif;display:grid;place-content:center;height:90vh;text-align:center">' +
  '<h1 style="font-size:22px">GTOpen has quit</h1><p>You can close this tab. To use GTOpen again, open the app.</p></body>';

/** The second question, when the server says what is still running. */
export function runningAsk(message) {
  const what = /still running: (.+)/.exec(message || '')?.[1] || 'a solve';
  return `GTOpen is still working on: ${what}.\n\nQuitting now throws that away. Quit anyway?`;
}

/** Ask, then quit. True once the server has agreed to end. */
export async function quitGTOpen({ quit, ask }) {
  if (!ask(QUIT_ASK)) return false;
  try {
    await quit(false);
  } catch (e) {
    if (e?.status !== 409) throw e;
    if (!ask(runningAsk(e.message))) return false;
    await quit(true);
  }
  return true;
}

export async function initQuit({ button, info, quit, ask, done, fail }) {
  if (!button || !(await info)?.packaged) return;
  button.classList.remove('hidden');
  button.addEventListener('click', async () => {
    button.disabled = true;
    try {
      if (await quitGTOpen({ quit, ask })) { done(); return; }
    } catch (e) { fail(e); }
    button.disabled = false;
  });
}
