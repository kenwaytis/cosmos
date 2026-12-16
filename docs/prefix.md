# Main personal conversation · request diagnostics

The Host can measure Cell requests for the designated main conversation. This is not evidence about external agents' private prompts, engineering sessions, title generation or a provider's cache implementation.

**Local prefix retention** compares the final JSON body assembled by `model::body`, after provider conversion, option overrides and tool wrapping. It is not a tokenizer or a byte comparison of HTTP framing. Treat route (protocol, endpoint, account, route identity, body model), request options and the tools/system/instructions header as required invariants. A change in any of these makes the comparison conservatively zero. Otherwise count header bytes plus the longest matching sequence of complete `input` or `messages` items. Sizes are compact JSON UTF-8 bytes of these logical units; options and array separators between items are not weighted. Changes inside one item get no partial credit. Beyond 8,191 separate items, compare the remaining tail as a single unit. Transport headers and credentials are not compared.

The denominator is the **previous successful regular input**, so appending a large result still retains 100% of the previous prefix. The first attempt or an empty baseline has no percentage. `same` and `append` preserve the prefix; `route`, `options`, `tools`, `system`, `history` and `shorter` describe the first incompatible unit or truncation. `compact` is a separate attempt with its own usage, not a replacement baseline. `epoch` identifies changed history following a successful compaction request; this is an observation, not proof of checkpoint publication. Failed, retried or cancelled attempts can have partial usage but do not advance the baseline.

**Provider usage** is independent. Input includes cache reads and, where reported separately by Messages, cache creation. Uncached means input minus cache reads, **including writes**; do not add the write count again. Output may include invisible reasoning. Missing counters are unknown, not zero. Invalid cache reads larger than input are not used. Local byte counts and context-window estimates do not fill in missing usage. There is no price calculation without a trustworthy applicable tariff. A stable prefix is neither a promise of a hit nor a saving in money.

`COSMOS_HOME/prefix-v1` stores one atomically replaced file per instrumented session: the latest regular baseline (chained SHA-256 fingerprints and sizes), a compaction flag and up to 32 attempt summaries in completion order. No request text, endpoints, account names, tool arguments, raw usage, provider errors or credentials are copied into this log. Treat it as private metadata, not anonymized data. Diagnostic I/O failure does not fail a conversation. Host-side `metrics::clear_prefix` invalidates outstanding attempts before removing the file.

## Offline reproduction

```sh
umask 077
profile=$(mktemp -d /tmp/csm-prefix-XXXXXX) || exit 1
COSMOS_HOME="$profile" TMPDIR="$profile" cargo test --locked --offline \
  --no-default-features --lib metrics::prefix -- --nocapture
```

`final_protocol_replay_matrix` runs synthetic journal projections through the OpenAI, DeepSeek, Responses, ChatGPT and Anthropic body builders. For each protocol the five append steps are a short turn, a memory update attached to a new input, a two-message `emit_chat` call and result, consecutive user messages, and a wake. Journal serialization/reload follows, then a model switch, a manual compaction request and a simulated summary handoff. The fixture supplies **zero cached tokens even on 100% retention**. `fresh_process_reloads_then_forgets` uses two separate test processes and a disposable profile to check persistence and stale-attempt suppression. The remaining test covers cancellation, missing/inconsistent usage, cache writes and bounded retention. These are deterministic protocol and persistence tests, not a live provider benchmark or an end-to-end Host restart test.

In the main Cell path local checkpoints do not create an HTTP attempt or consume model tokens. A committed local checkpoint also arms the `epoch` marker for the next changed projection. A full forget clears the baseline instead. Memory extraction has a separate usage source and cannot replace the conversation baseline. The local usage ledger records attempt metadata, not messages. A cache hit rate requires both reported input and cache reads; aggregate rates use their sums over the same known pairs.
