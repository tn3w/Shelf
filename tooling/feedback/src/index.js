import { EmailMessage } from "cloudflare:email";
import { DurableObject } from "cloudflare:workers";
import PostalMime from "postal-mime";

const REPOSITORY = "tn3w/Shelf";
const SUBJECT = /^Shelf (\d+\.\d+\.\d+) (bug report|feature request)(?:: (.+))?$/;
const MARKER = "Sent from Shelf";
const LOG_MARKER = "--- log ---";
const MAIL_SIGNATURE = /^\s*Sent (from|with) \[?Proton ?Mail\b.*$/gim;
const LABELS = { "bug report": "bug", "feature request": "enhancement" };
const MAX_MESSAGE_BYTES = 512 * 1024;
const MAX_DESCRIPTION = 10_000;
const MAX_LOG = 50_000;
const DAILY_PER_SENDER = 3;
const DAILY_TOTAL = 30;

export default {
  async email(message, env) {
    if (message.rawSize > MAX_MESSAGE_BYTES) return message.setReject("Message too large");

    const email = await PostalMime.parse(message.raw);
    const subject = email.subject?.replace(/\s+/g, " ").trim() ?? "";
    const [, version, kind, title] = subject.match(SUBJECT) ?? [];
    const text = stripSignature(email.text ?? "");
    if (!kind || !text.includes(MARKER)) return message.setReject("Not a Shelf report");

    if (!(await allowed(env, message.from))) return message.setReject("Too many reports");

    const report = issue(`Shelf ${version} ${kind}`, kind, title, text);
    const response = await createIssue(env, report);
    if (!response.ok) return message.forward(env.FALLBACK);

    const { html_url: link } = await response.json();
    await message.reply(confirmation(message, email, link)).catch(() => {});
  },
};

function stripSignature(text) {
  return text.replaceAll("\r\n", "\n").replace(MAIL_SIGNATURE, "").trim();
}

async function allowed(env, sender) {
  const bytes = new TextEncoder().encode(sender.toLowerCase());
  const digest = await crypto.subtle.digest("SHA-256", bytes);
  const senderHash = btoa(String.fromCharCode(...new Uint8Array(digest)));
  return env.LIMITER.getByName("daily").allow(senderHash);
}

export class Limiter extends DurableObject {
  async allow(senderHash) {
    const counts = await this.ctx.storage.get([senderHash, "all"]);
    const senderCount = counts.get(senderHash) ?? 0;
    const total = counts.get("all") ?? 0;
    if (senderCount >= DAILY_PER_SENDER || total >= DAILY_TOTAL) return false;

    await this.ctx.storage.put({ [senderHash]: senderCount + 1, all: total + 1 });
    if (!(await this.ctx.storage.getAlarm())) {
      await this.ctx.storage.setAlarm(Date.now() + 24 * 60 * 60 * 1000);
    }
    return true;
  }

  async alarm() {
    await this.ctx.storage.deleteAll();
  }
}

function issue(subject, kind, title, text) {
  const [report, log = ""] = text.split(LOG_MARKER);
  const description = defuseMentions(report.replace(MARKER, "").trim())
    .slice(0, MAX_DESCRIPTION);
  const heading = defuseMentions(title ?? description.split("\n")[0]).slice(0, 100);
  const body = [`> ${subject}`, description, logDetails(log.trim())]
    .filter(Boolean)
    .join("\n\n");

  return { title: heading || subject, body, labels: [LABELS[kind], "from-app"] };
}

function defuseMentions(text) {
  return text.replaceAll("@", "@\u200b");
}

function logDetails(log) {
  if (!log) return "";
  const tail = log.slice(-MAX_LOG).replaceAll("```", "'''");
  return `<details><summary>Log</summary>\n\n\`\`\`text\n${tail}\n\`\`\`\n</details>`;
}

function createIssue(env, issue) {
  return fetch(`https://api.github.com/repos/${REPOSITORY}/issues`, {
    method: "POST",
    headers: {
      Authorization: `Bearer ${env.GITHUB_TOKEN}`,
      Accept: "application/vnd.github+json",
      "User-Agent": "shelf-feedback",
    },
    body: JSON.stringify(issue),
  });
}

function confirmation(message, email, link) {
  const raw = [
    `From: Shelf <${message.to}>`,
    `To: ${message.from}`,
    `Subject: Re: ${email.subject.replace(/\s+/g, " ").trim()}`,
    `Message-ID: <${crypto.randomUUID()}@shlf.bid>`,
    `In-Reply-To: ${email.messageId}`,
    `References: ${email.messageId}`,
    `Date: ${new Date().toUTCString()}`,
    "Auto-Submitted: auto-replied",
    "MIME-Version: 1.0",
    "Content-Type: text/plain; charset=utf-8",
    "",
    "Thanks, your report is now a GitHub issue:",
    link,
    "",
    "Follow it there for updates. Replies to this address are not read.",
  ].join("\r\n");
  return new EmailMessage(message.to, message.from, raw);
}
