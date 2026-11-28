const SITE_KEY = '0x4AAAAAAGXNYIuR63qx4YII';
const TURNSTILE = 'https://challenges.cloudflare.com/turnstile/v0/api.js';
const VERIFIED ='shelf-verified-until';
const VERIFIED_FOR = 6 * 24 * 3600 * 1000;
let unlocking;

const remember = (until) => {
  try {
    localStorage.setItem(VERIFIED, until);
  } catch {}
};

const verified = () => {
  try {
    return Number(localStorage.getItem(VERIFIED)) > Date.now();
  } catch {
    return false;
  }
};

const send = async (token) => {
  const response = await fetch('/api/turnstile', { method: 'POST', body: token });
  if (response.ok) remember(Date.now() + VERIFIED_FOR);
};

const render = (resolve) => () => {
  const box = document.body.appendChild(document.createElement('div'));
  turnstile.render(box, {
    sitekey: SITE_KEY,
    callback: (token) => send(token).finally(resolve),
    'error-callback': resolve,
  });
};

function unlock() {
  remember(0);
  unlocking ??= new Promise((resolve) => {
    globalThis.onTurnstile = render(resolve);
    const script = document.createElement('script');
    script.src = `${TURNSTILE}?onload=onTurnstile&render=explicit`;
    document.head.append(script);
  });
  return unlocking;
}

if (self.document?.body && !verified()) unlock();
