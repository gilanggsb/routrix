# Privacy firewall guide

The privacy firewall checks your prompts before they leave Routrix for an AI provider. All
its settings are on the Privacy page of the dashboard (`/dashboard/privacy`).

## modes

The mode is the main switch. Change it on the Privacy page, Policy tab, Mode card.
When you pick the Log only, Redact or Block card and save, every category is set to that action.
This replaces the actions you set per category.

- Off: no scanning. Nothing is recorded.
- Log only: findings are recorded (never the values). Your traffic does not change. This is the default.
- Redact: matches are replaced with placeholders such as <RTX_EMAIL_1>. The real values are put back in the answer.
- Block: requests with sensitive data are rejected.

While the mode is not Off, each category follows its own action. So a category set to Log only
stays unchanged even when the mode is Redact or Block.

The "Use recommended actions" button sets: credential to Block; secret, email, phone, NIK and
card to Redact; IP address to Log only. Person name and address stay on Log only.

## categories

A category is a type of sensitive data. See them on the Privacy page, Policy tab, under
"What to look for". Press "Customize per type" to change one.

- Email: email addresses.
- Phone: phone numbers.
- NIK: Indonesian national ID numbers.
- Card: payment card numbers.
- IP address: IPv4 and IPv6 addresses.
- Person name: names. Routrix has no model that finds names in free text, so names are caught only by custom rules.
- Address: addresses. Found by Indonesian address patterns (street, RT/RW, kode pos, administrative units).
- Credential: provider API keys. Routrix's own credentials are always blocked.
- Secret: other keys and tokens, found by their shape or by custom rules.

The names and addresses model is off by default. Turn it on in its row under "What to look for".
Routrix downloads it once, and your text stays on your server. It uses a lot of memory
(about 0.5 GB or more) and it still misses some names and addresses.

No detection is perfect. Images and files are not checked.

## actions

An action says what happens when a category is found. Change it on the Privacy page, Policy
tab, "Customize per type".

- Log only: record the finding and send the text unchanged.
- Redact: replace the value with a placeholder before it leaves Routrix, then put it back in the answer.
- Block: reject the whole request.

A guess based only on the shape of a key is never blocked. It is redacted instead.

For one single rule, use the Privacy page, Rules tab. Each rule can use "Same as type", Off,
Log only, Redact or Block. "Always allow" on the same tab lists values that are never reported.
You can also add your own custom rules there.

## onGuardFailure

This setting says what happens when a safety check itself fails, for example when redacted text
still holds a finding. Change it on the Privacy page, Policy tab, "If checking fails".

- Stop the request (safer): the request is rejected. This is the default.
- Send it anyway (riskier): the request is sent without the full protection.

## try-it

"Try it" lets you test the rules without sending anything to an AI provider. Press the "Try it"
button at the top of the Privacy page, paste a text, and press "Scan text". You see what was found,
where, and which action applies. The text is not stored. The preview also checks the saved
provider keys of active connections, but not Routrix's own API keys.

## findings

The Findings tab of the Privacy page shows what the firewall found: counts per day, per data
type, per API key and the top rules. It never shows the values. Click a top rule to open it on
the Rules tab, for example when it reports too many false alarms.

## how-to-set

1. Open the Privacy page (`/dashboard/privacy`).
2. On the Policy tab, pick a mode card. It sets every category to that action.
3. Press "Save privacy settings" in the save bar. A mode change asks you to confirm. Save the
   mode first, because saving a new mode replaces the actions you set per category.
4. Then press "Use recommended actions" (a good start), or under "What to look for" press
   "Customize per type" to change one category.
5. Set "If checking fails". "Stop the request (safer)" is the default.
6. Press "Save privacy settings" again.
7. Press "Try it" with a sample text to check the result.

To start carefully, keep Log only for a few days, look at the Findings tab, then switch to Redact.
An API key can have its own policy that replaces some of these settings. See the key's settings on the Keys page.

Custom rules can also be proposed from chat. Nothing is saved until the user allows it.

- A keyword is required. The regex only runs when a keyword appears in the text.
- Pick one of the 9 categories and say which one you picked. The rule's action follows its category.
- Always give `match` and `noMatch` samples to test the rule.
- Example for NPWP (Indonesian tax number): keyword `npwp`, category `nik`.

Never say you will add or change something that the tool cannot do or that was refused. Say what
happened and point to the Privacy page.

Do not repeat sample sensitive values after a rule is saved.
