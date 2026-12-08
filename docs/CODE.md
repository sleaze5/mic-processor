# Code

These rules apply to all Rust code, including tests and `xtask`. [ARCHITECTURE.md](./ARCHITECTURE.md) says which module owns the code, [AUDIO.md](./AUDIO.md) gives the rules for audio threads and DSP code, and [PLATFORM.md](./PLATFORM.md) covers Windows APIs. Comments, errors, and test names also follow [WRITING.md](./WRITING.md).

## Self-documenting code

The code is the reference for its own details. The documents in `docs/` give rules and point to the code.

- Make the code explain itself with exact names, small functions that each do one thing, and an obvious structure.
- Add a doc comment to an item only when its name and signature do not say how to use it, such as a required call order or a side effect. Do not write module headers that summarize the file.
- Write a detail that a reader needs in the code that it belongs to, not in `docs/`.

## Comments

The code has no comments by default. These rules also apply to comments in TOML and YAML files.

For each comment, take the first step that works:

1. Remove it, when the code says the same thing.
2. Rewrite the code so that it says the same thing, then remove the comment. Use an exact name, a named constant, a named variable, a function, or a step name in a workflow. A constant shows how it is derived, such as `PROCESSING_SAMPLE_RATE as usize / 100`, not `480`.
3. Keep it only for a fact that the code cannot show, in one short and direct line.

These facts can stay as a comment:

- A Windows, device, crate, or format behavior, such as a buffer layout or an undocumented interface.
- The reason for an order, a memory ordering, a real-time constraint, or a setting.
- The source of a formula or a number, such as a standard, and the derivation of an expected test value.
- A `// SAFETY:` comment, which every `unsafe` block needs.
- Why the state stays valid after a discarded `Result`, a `let _ =`, or an empty error branch. Each of them needs this comment.
- The other name of a glossary term, as [Naming](#naming) describes.

A kept comment:

- States the fact, not the code. It does not restate what the code does.
- Uses as few words as possible, in one line when one line is enough, without filler, parentheses for a second idea, or semicolons.
- Is a full sentence that ends with a period, with the case that [WRITING.md](./WRITING.md#capitalization) gives.

## Naming

A name tells the reader what the code does without its implementation. A name that is too long is better than a name that is too short or vague. These rules apply to every name: functions, methods, variables, parameters, fields, types, traits, enum variants, constants, statics, modules, files, and tests.

- Follow the case conventions of Rust: `snake_case` for functions, variables, and modules, `UpperCamelCase` for types, traits, and enum variants, and `SCREAMING_SNAKE_CASE` for constants and statics.
- Name a thing by what it represents or does in the problem domain, not by its type or how it works: `channel_weights`, not `vec` or `data`.
- Name a concept of the app with its [glossary](./WRITING.md#glossary) term, such as `block`, not `buffer`, also when a Windows API or a crate uses another name. Where the code uses the other name, add a comment that names both: "`rtrb` calls the queue a ring buffer."
- Use US spelling, as [WRITING.md](./WRITING.md#sentences) describes, such as `normalize` and `canceled`. Keep the spelling of a name that another API defines.
- Write full words, such as `configuration`, `parameter`, `sample`, and `message`, not `cfg`, `param`, `smp`, or `msg`. Only these short forms are allowed:
    - Acronyms that are words of their own: `ID`, `URL`, `API`, `UI`, `JSON`, `COM`, `WASAPI`, `MMCSS`, `DSP`, `EQ`, `RNNoise`, `dBFS`, and `dBTP`. In Rust, write an acronym as one word in the case of the name: `EndpointId`, `endpoint_id`, and `ceiling_dbtp`.
    - `q` for the quality factor of a filter, and the coefficient names of the Audio EQ Cookbook, such as `b0` and `a1`.
    - `x` and `y` for coordinates.
- Outside these short forms, do not use single letters, `tmp`, `buf`, `val`, `data`, `info`, `item`, `result`, `res`, `obj`, or numbered names such as `block1` when a more specific name exists. Name a loop variable after what it holds: `for sample in block` and `for (index, weight) in weights.iter().enumerate()`.
- Make a name match the behavior completely. A function named `read` or `find` does not change state. A function that does two things names both, or is split. Rename a name when its behavior changes.
- Start a function or method with a verb that says what it does: `select_route`, `find_vb_audio_cables`, and `write_settings`. A getter that returns a field takes the name of the field without `get_`, as the Rust API guidelines say. A constructor may be `new`.
- Start a boolean with `is`, `has`, `can`, `should`, or `was`, and state it positively: `is_active`, not `not_active`.
- Name a collection in the plural, such as `endpoints`, and a map by both sides, such as `endpoint_by_id` and `weight_by_channel`.
- Put computed qualifiers at the end, and include the unit where a value has one: `period_frames`, `duration_milliseconds`, `latency_samples`, and `channel_count`.
- Name a count with `_count` and a position with `_index`, such as `channel_count` and `band_index`. Do not use `number`, `num`, or `n` for either, because the reader cannot tell which one it means.
- Use matched opposites consistently: `begin` and `end`, `start` and `stop`, `open` and `close`, `add` and `remove`, `input` and `output`, `capture` and `render`, and `previous` and `next`.
- Use one verb for each concept across the codebase, such as `read`, `load`, or `find`.
- Give each variable one purpose. Do not reuse a variable for a second meaning, and do not encode special meanings in values, such as `-1` for an error. Use an `Option` or an enum.
- Do not use generic type names such as `Manager`, `Helper`, `Util`, or `Data` for something new. Name it after its one capability.
- Do not add temporal or implementation words, such as `new_route`, `route_v2`, or `endpoint_vec`, unless two variants exist in the same scope.
- If no accurate name fits, the code probably does too much. Split it before you name it.

## Rust rules

- Format with `cargo xtask format`. `.rustfmt.toml` sets hard tabs, a maximum width of 88, and the 2024 style.
- The `[lints]` tables of `Cargo.toml` deny Clippy `all` and warn on `pedantic`. `cargo xtask check` turns every warning into an error.
- Never write an `allow` attribute. When the code cannot avoid a lint, write `#[expect(lint, reason = "...")]` on the smallest item.
- Give every `unsafe` block a `// SAFETY:` comment that says why the code is sound.
- Handle every error. [ARCHITECTURE.md](./ARCHITECTURE.md#errors) says how errors reach the user.
- Do not use `unwrap` or `expect` outside tests. The exception is a failure that an invariant makes impossible: use `expect`, with a message that names the invariant.
- Export only what another module or a test uses.

## Correctness

- Do not suppress lint or type errors.
- Do not trade correctness, real-time safety, or maintainability for a speculative performance improvement.

## Tests

Tests are welcome where they can catch a real bug. Only good tests are allowed.

- Test behavior through the public interface of a module, never its internals.
- Give every assertion an expected value that you know independently, ideally exact.
- Build test input without the code under test. For example, write sample bytes with `to_le_bytes`, not with the encoder of the app.
- Do not write a test that repeats the implementation, cannot fail, or only runs code for coverage. Remove such a test when you find one.
- Do not swallow errors in tests.
- Keep tests deterministic: use seeded pseudo-random values and simulated clocks. Do not read the wall clock or sleep.
- Mark a hardware integration test with `#[ignore]`. It is the only kind of test that may use real devices and time. `cargo xtask test --hardware` runs it.
- Use a table-driven loop for boundary cases when it keeps the test clear.
- Name a test after the behavior that it checks, such as `saved_output_that_is_unavailable_is_never_replaced`.
- Do not debug with print output.
- When a test fails, fix the code, not the expected value, unless the expected value was wrong.

## Simplicity

- Do not add abstractions, options, or parameters for hypothetical future needs. Add a parameter only when two callers pass different values.
- Do not choose behavior by comparing a string, such as the text of an error. Pass the difference as a parameter or an enum value.
- Search for an existing function before you write one, and reuse or extend it. Never leave two implementations of the same behavior.
- Do not write a wrapper that only passes a call through to another function. Call that function.
- Define a type or value that several modules need once, in the module that owns it.
- Put code that changes together in one module, so that one change touches one module.
- Set state that must change together in one function or one type, so that no caller can set one part without the other.
- Put the fields that every variant of an enum has in a struct that holds the enum, instead of a copy in each variant with an accessor that matches on all of them.
- Put a step that every caller must take, such as a reset before a switch, inside the function that the callers call. A caller must not need to know a call order or a convention.
- Keep public interfaces and data models minimal, typed, and consistent with existing code.
- Remove dead code, commented-out code, and debug output such as `println!` and `dbg!`. When a change makes a function, field, variant, or parameter unused, remove it in the same change.
- Before you call code unused, search the whole repository, including `tests/`, `xtask/`, and `build.rs`.
- Follow the style of the surrounding code.

## Code checklist

- [ ] Each name follows [Naming](#naming). Each place that uses another name for a glossary term has a comment that names both.
- [ ] The code explains itself. No comment restates the code, summarizes a module, or repeats a name and a signature.
- [ ] Each comment that remains is one the code cannot replace: a better name, a named constant, a named variable, or a function would not say the same thing.
- [ ] Each comment that remains states one fact from the list in [Comments](#comments), in as few words as possible.
- [ ] No magic number remains without a name, and each named constant shows how it is derived.
- [ ] `cargo xtask format` and `cargo xtask check` pass. No `allow` attribute exists, and each `expect` attribute has a reason and sits on the smallest item.
- [ ] Each `unsafe` block has a `// SAFETY:` comment.
- [ ] Every error is handled. No `unwrap` exists outside tests, and each `expect` names its invariant.
- [ ] Each new test checks behavior through a public interface, with an independently known expected value, and is deterministic or marked as a hardware test.
- [ ] No abstraction, option, or parameter serves only a hypothetical need.
- [ ] The change reuses existing code and leaves one implementation of each behavior, with no pass-through wrapper.
- [ ] Code that changes together is in one module.
- [ ] No caller must know a call order or a step that the function it calls could take.
- [ ] No dead code, commented-out code, or debug output remains. Nothing that the change made unused remains.
- [ ] The code follows the style of the surrounding code.
