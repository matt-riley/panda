use super::*;
use rquickjs::{
    CatchResultExt, Context as JsContext, Ctx, Error as JsError, Exception, Function, Promise,
    Runtime, function::Constructor,
};
use serde_json::value::RawValue;
use std::{
    cell::{Cell, RefCell},
    io,
    rc::Rc,
};

fn invoke(name: String, arguments: String) -> Result<String> {
    ensure!(
        arguments.len() <= argument_limit(&name),
        "nested arguments exceed size limit (16 KiB for ordinary calls)"
    );
    let args = serde_json::from_str(&arguments)?;
    exchange(WorkerMessage::Invoke { name, args })
}

fn parse_batch(json: &str) -> Result<Vec<(String, Value)>> {
    ensure!(
        json.len() <= MAX_IMAGE_URL_BYTES + 1024,
        "nested batch exceeds argument limit"
    );
    let requests: Vec<(String, Value)> = serde_json::from_str(json)?;
    ensure!(
        !requests.is_empty() && requests.len() <= 4,
        "invalid nested batch size"
    );
    for (name, args) in &requests {
        ensure!(
            args.to_string().len() <= argument_limit(name),
            "nested arguments exceed size limit (16 KiB for ordinary calls)"
        );
    }
    Ok(requests)
}

fn exchange(message: WorkerMessage) -> Result<String> {
    send(&mut io::stdout().lock(), &message)?;
    let result: Result<String, String> = receive(&mut io::stdin().lock(), REPLY_FRAME)?;
    result.map_err(anyhow::Error::msg)
}

fn run_script(ctx: &Ctx<'_>, code: &str) -> rquickjs::Result<()> {
    let text: Function = ctx.globals().get("text")?;
    let async_function: Constructor = ctx.eval("(async () => {}).constructor")?;
    let script: Function = async_function.construct((format!("\"use strict\";\n{code}"),))?;
    let flush: Function = ctx.globals().get("__flushTools")?;
    ctx.globals().remove("__flushTools")?;
    let promise: Promise = script.call(())?;
    let value: rquickjs::Value = loop {
        // Stop at script completion, not at the end of the microtask queue.
        match promise.finish() {
            Err(JsError::WouldBlock) => {
                if !flush.call::<_, bool>(())? {
                    return Err(Exception::throw_message(
                        ctx,
                        "Codemode is waiting on a promise with no pending tool",
                    ));
                }
            }
            result => break result?,
        }
    };
    if !value.is_undefined() {
        text.call::<_, ()>((value,))?;
    }
    Ok(())
}

fn finish(result: Result<ScriptOutput>) -> Result<()> {
    let output = result.unwrap_or_else(|err| ScriptOutput {
        text: String::new(),
        error: Some(err.to_string()),
        offsets: Vec::new(),
        items: Vec::new(),
    });
    send(&mut io::stdout().lock(), &WorkerMessage::Finished(output))
}

const CONSOLE_OPEN: &str = "<console_output>\n";
const CONSOLE_CLOSE: &str = "\n</console_output>";

#[derive(Default)]
struct OutputBuffer {
    text: Option<String>,
    console: Option<String>,
    offsets: Vec<usize>,
    items: Vec<panda_core::OutputItem>,
}

impl OutputBuffer {
    fn append(&mut self, value: String, console: bool) -> Result<()> {
        let wrapper = if console || self.console.is_some() {
            CONSOLE_OPEN.len() + CONSOLE_CLOSE.len()
        } else {
            0
        };
        // Each existing group contributes its bytes and one separator in the new result.
        let size = value.len()
            + wrapper
            + self.text.as_ref().map_or(0, |s| s.len() + 1)
            + self.console.as_ref().map_or(0, |s| s.len() + 1);
        ensure!(size <= MAX_OUTPUT_BYTES, OUTPUT_LIMIT_ERROR);
        if !console {
            ensure!(self.items.len() < 4096, "too many output items");
            let start = self.text.as_ref().map_or(0, |s| s.len() + 1);
            self.items.push(panda_core::OutputItem::Text {
                start,
                end: start + value.len(),
            });
        }
        let group = if console {
            &mut self.console
        } else {
            &mut self.text
        };
        if let Some(lines) = group {
            lines.push('\n');
            lines.push_str(&value);
        } else {
            *group = Some(value);
        }
        Ok(())
    }

    fn finish(mut self, error: Option<String>) -> ScriptOutput {
        if let Some(console) = &self.console {
            let start = self.text.as_ref().map_or(0, |s| s.len() + 1);
            let end = start + CONSOLE_OPEN.len() + console.len() + CONSOLE_CLOSE.len();
            self.items
                .push(panda_core::OutputItem::Console { start, end });
        }
        ScriptOutput {
            items: std::mem::take(&mut self.items),
            offsets: std::mem::take(&mut self.offsets),
            text: self.render(),
            error,
        }
    }
    fn render(self) -> String {
        let Some(console) = self.console else {
            return self.text.unwrap_or_default();
        };
        match self.text {
            Some(text) => format!("{text}\n{CONSOLE_OPEN}{console}{CONSOLE_CLOSE}"),
            None => format!("{CONSOLE_OPEN}{console}{CONSOLE_CLOSE}"),
        }
    }
}

fn evaluate(code: &str, catalog: &RawValue) -> Result<ScriptOutput> {
    let runtime = Runtime::new()?;
    // A full-size encoded image can coexist with its JS block and protocol string.
    runtime.set_memory_limit(64 * 1024 * 1024);
    runtime.set_max_stack_size(256 * 1024);
    let context = JsContext::full(&runtime)?;
    // Err latches the first output limit error, even if the script catches the text() error.
    let output: Rc<RefCell<Result<OutputBuffer, String>>> =
        Rc::new(RefCell::new(Ok(OutputBuffer::default())));
    let buffer = output.clone();
    context.with(|ctx| -> Result<ScriptOutput> {
        ctx.globals()
            .set("__catalog", ctx.json_parse(catalog.get())?)?;
        ctx.globals().set(
            "__load",
            Function::new(ctx.clone(), |ctx: Ctx<'_>, key: String| {
                if key.encode_utf16().count() > storage::TOTAL_CHARS {
                    return Ok(String::new());
                }
                exchange(WorkerMessage::Load { key })
                    .map_err(|e| Exception::throw_message(&ctx, &e.to_string()))
            })?,
        )?;
        ctx.globals().set(
            "__store",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'_>, key: String, json: Option<String>| {
                    let size = json.as_deref().map_or(0, |s| s.encode_utf16().count());
                    if size > storage::VALUE_CHARS {
                        return Err(Exception::throw_message(
                            &ctx,
                            "Codemode store value exceeds 256 Ki characters",
                        ));
                    }
                    if key.encode_utf16().count() + size > storage::TOTAL_CHARS {
                        return Err(Exception::throw_message(
                            &ctx,
                            "Codemode store exceeds 1 Mi characters",
                        ));
                    }
                    exchange(WorkerMessage::Store { key, json })
                        .map_err(|e| Exception::throw_message(&ctx, &e.to_string()))
                },
            )?,
        )?;
        ctx.globals()
            .set("__asyncMode", ScriptOptions::parse(code)?.asynchronous)?;
        ctx.globals().set(
            "__batch",
            Function::new(ctx.clone(), |ctx: Ctx<'_>, json: String| {
                let result = parse_batch(&json).and_then(|req| exchange(WorkerMessage::Batch(req)));
                result.map_err(|e| Exception::throw_message(&ctx, &e.to_string()))
            })?,
        )?;
        ctx.globals().set(
            "__invoke",
            Function::new(ctx.clone(), |ctx: Ctx<'_>, name: String, args: String| {
                invoke(name, args).map_err(|e| Exception::throw_message(&ctx, &e.to_string()))
            })?,
        )?;
        ctx.globals().set(
            "__emit",
            Function::new(
                ctx.clone(),
                move |ctx: Ctx<'_>, value: String, console: bool| {
                    let mut slot = buffer.borrow_mut();
                    let out = match slot.as_mut() {
                        Ok(out) => out,
                        Err(msg) => return Err(Exception::throw_message(&ctx, msg)),
                    };
                    if let Err(err) = out.append(value, console) {
                        let msg = err.to_string();
                        *slot = Err(msg.clone());
                        return Err(Exception::throw_message(&ctx, &msg));
                    }
                    Ok(())
                },
            )?,
        )?;
        let image_buffer = output.clone();
        ctx.globals().set(
            "__image",
            Function::new(ctx.clone(), move |ctx: Ctx<'_>, url: String| {
                let result = (|| -> Result<()> {
                    ensure!(
                        url.len() <= MAX_IMAGE_URL_BYTES,
                        "Codemode image budget exceeded"
                    );
                    let mut slot = image_buffer.borrow_mut();
                    let buffer = slot.as_mut().map_err(|msg| anyhow::anyhow!("{msg}"))?;
                    ensure!(buffer.items.len() < 4096, "too many output items");
                    exchange(WorkerMessage::Image { url })?;
                    buffer.items.push(panda_core::OutputItem::Image {
                        index: buffer.offsets.len(),
                    });
                    buffer
                        .offsets
                        .push(buffer.text.as_ref().map_or(0, String::len));
                    Ok(())
                })();
                result.map_err(|e| Exception::throw_message(&ctx, &e.to_string()))
            })?,
        )?;
        let running = Rc::new(Cell::new(true));
        let exit_enabled = running.clone();
        let exit_output = output.clone();
        ctx.globals().set(
            "exit",
            Function::new(ctx.clone(), move || {
                if !exit_enabled.get() {
                    return;
                }
                // The worker serves one script. Finish its protocol before stopping, so
                // catch/finally blocks and queued jobs cannot run tools after exit().
                let sent = finish(
                    exit_output
                        .replace(Err(OUTPUT_LIMIT_ERROR.into()))
                        .map_err(anyhow::Error::msg)
                        .map(|buffer| buffer.finish(None)),
                );
                std::process::exit(if sent.is_ok() { 0 } else { 1 });
            })?,
        )?;
        ctx.eval::<(), _>(include_str!("bindings.js"))?;
        let result = run_script(&ctx, code);
        // Freeze output before formatting an exception, which may run JS getters.
        running.set(false);
        let buffer = output
            .replace(Err(OUTPUT_LIMIT_ERROR.into()))
            .map_err(anyhow::Error::msg)?;
        let error = result
            .catch(&ctx)
            .err()
            .map(|err| err.to_string().chars().take(MAX_ERROR_CHARS).collect());
        Ok(buffer.finish(error))
    })
}

pub fn worker() -> Result<()> {
    let (script, catalog): (String, Box<RawValue>) =
        receive(&mut io::stdin().lock(), REQUEST_FRAME)?;
    ensure!(script.len() <= SCRIPT_BYTES, "script exceeds 64 KiB");
    finish(evaluate(&script, &catalog))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn completion_does_not_run_detached_jobs() {
        let catalog = RawValue::from_string("[]".into()).unwrap();
        let output = evaluate(
            "await 0; queueMicrotask(() => text('detached')); return 'done';",
            &catalog,
        )
        .unwrap();
        assert_eq!(output.error, None);
        assert_eq!(output.text, "done");
    }

    #[test]
    fn pending_script_reports_stall_or_failed_job() {
        let catalog = RawValue::from_string("[]".into()).unwrap();
        for (code, diagnostic) in [
            ("await new Promise(() => {});", "no pending tool"),
            (
                "queueMicrotask(() => { throw Error('job failed'); }); await 0;",
                "job failed",
            ),
        ] {
            let output = evaluate(code, &catalog).unwrap();
            let error = output.error.unwrap();
            assert!(error.contains(diagnostic), "{error}");
        }
    }

    #[test]
    fn too_many_output_items_error_is_preserved() {
        let catalog = RawValue::from_string("[]".into()).unwrap();
        // Exceeding 4096 text() items should report "too many output items", not the 1 MiB error,
        // both when uncaught and when caught by the script.
        for code in [
            "for (let i = 0; i < 4097; i++) text('a');",
            "let caught = ''; try { for (let i = 0; i < 4097; i++) text('a'); } catch (e) { caught = e.message; } if (!caught.includes('too many output items')) throw Error('wrong caught: ' + caught);",
        ] {
            let err = evaluate(code, &catalog).err().unwrap();
            assert_eq!(err.to_string(), "too many output items");
        }

        // Byte-limit overflow still reports OUTPUT_LIMIT_ERROR.
        let err = evaluate("text('x'.repeat(1024 * 1024 + 1));", &catalog)
            .err()
            .unwrap();
        assert_eq!(err.to_string(), OUTPUT_LIMIT_ERROR);
    }

    #[test]
    fn request_frame_accommodates_large_mcp_tool_catalog() {
        let entries: Vec<ToolEntry> = (0..1024)
            .map(|i| ToolEntry {
                name: format!("mcp_srv_tool_{i}"),
                description: format!("Tool {i}: {}", "d".repeat(1024)),
                namespace: "mcp.srv".into(),
                output: "json",
            })
            .collect();
        let script = format!(
            "return ALL_TOOLS.length; // {}",
            "s".repeat(SCRIPT_BYTES - 40)
        );
        assert!(script.len() <= SCRIPT_BYTES);

        let mut wire = Vec::new();
        send(&mut wire, &(&script, &entries)).unwrap();
        assert!(
            wire.len() > 6 * SCRIPT_BYTES + 16 * 1024,
            "expected large catalog to exceed old REQUEST_FRAME"
        );
        let (decoded_script, decoded_catalog): (String, Box<RawValue>) =
            receive(&mut wire.as_slice(), REQUEST_FRAME).unwrap();
        assert_eq!(decoded_script, script);
        let output = evaluate(&decoded_script, &decoded_catalog).unwrap();
        assert_eq!(output.error, None);
        assert_eq!(output.text, "1024");
    }

    #[test]
    fn parse_batch_enforces_per_call_limits_and_allows_wrapper_overhead() {
        // Near-limit classify call wrapped in a 1-element batch array exceeds MAX_IMAGE_URL_BYTES
        // as a whole batch string, but the per-call argument is within MAX_IMAGE_URL_BYTES.
        let payload = "a".repeat(MAX_IMAGE_URL_BYTES - 16);
        let single_classify =
            serde_json::to_string(&json!([["classify", {"image": payload}]])).unwrap();
        assert!(single_classify.len() > MAX_IMAGE_URL_BYTES);
        let parsed = parse_batch(&single_classify).unwrap();
        assert_eq!(parsed.len(), 1);

        // Ordinary tool exceeding 16 KiB is rejected by per-call validation.
        let big_ordinary =
            serde_json::to_string(&json!([["read", {"path": "x".repeat(ARG_BYTES)}]])).unwrap();
        assert!(parse_batch(&big_ordinary).is_err());
    }

    #[test]
    fn async_classify_calls_are_not_batched_together() {
        let runtime = Runtime::new().unwrap();
        let context = JsContext::full(&runtime).unwrap();
        let events: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let invoke_events = events.clone();
        let batch_events = events.clone();
        let emitted: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let emit_buf = emitted.clone();

        context.with(|ctx| {
            let catalog = json!([
                {"name": "classify", "description": "classify", "namespace": "models", "output": "json"},
                {"name": "ls", "description": "ls", "namespace": "workspace", "output": "json"},
            ]);
            ctx.globals()
                .set("__catalog", ctx.json_parse(catalog.to_string()).unwrap())
                .unwrap();
            ctx.globals().set("__asyncMode", true).unwrap();
            ctx.globals()
                .set(
                    "__invoke",
                    Function::new(ctx.clone(), move |name: String, _args: String| {
                        invoke_events.borrow_mut().push(format!("invoke:{name}"));
                        json!({"label": name}).to_string()
                    })
                    .unwrap(),
                )
                .unwrap();
            ctx.globals()
                .set(
                    "__batch",
                    Function::new(ctx.clone(), move |raw: String| {
                        let reqs: Vec<(String, Value)> = serde_json::from_str(&raw).unwrap();
                        let names: Vec<_> = reqs.iter().map(|(n, _)| n.as_str()).collect();
                        batch_events
                            .borrow_mut()
                            .push(format!("batch:{}", names.join(",")));
                        let replies: Vec<Result<String, String>> = reqs
                            .iter()
                            .map(|(n, _)| Ok(json!({"ok": n}).to_string()))
                            .collect();
                        serde_json::to_string(&replies).unwrap()
                    })
                    .unwrap(),
                )
                .unwrap();
            ctx.globals()
                .set(
                    "__emit",
                    Function::new(ctx.clone(), move |val: String, _console: bool| {
                        emit_buf.borrow_mut().push(val);
                    })
                    .unwrap(),
                )
                .unwrap();
            ctx.globals()
                .set("__load", Function::new(ctx.clone(), |_: String| String::new()).unwrap())
                .unwrap();
            ctx.globals()
                .set("__store", Function::new(ctx.clone(), |_: String, _: Option<String>| ()).unwrap())
                .unwrap();
            ctx.globals()
                .set("__image", Function::new(ctx.clone(), |_: String| ()).unwrap())
                .unwrap();
            ctx.eval::<(), _>(include_str!("bindings.js")).unwrap();

            let code = r#"
                const results = await Promise.all([
                    tools.ls({}),
                    tools.ls({}),
                    tools.classify({image: "a"}),
                    tools.classify({image: "b"}),
                    tools.ls({}),
                    tools.ls({}),
                ]);
                return results.length;
            "#;
            run_script(&ctx, code).unwrap();
        });

        assert_eq!(
            *events.borrow(),
            vec![
                "batch:ls,ls",
                "invoke:classify",
                "invoke:classify",
                "batch:ls,ls",
            ]
        );
        assert_eq!(*emitted.borrow(), vec!["6"]);
    }

    proptest! {
        #[test]
        fn mixed_output_fits_exactly_at_the_rendered_byte_limit(
            items in prop::collection::vec((any::<bool>(), ".{0,12}"), 0..8),
            last_is_console in any::<bool>(),
            over in any::<bool>(),
        ) {
            let mut buffer = OutputBuffer::default();
            let (mut text, mut console) = (Vec::new(), Vec::new());
            for (log, value) in items {
                buffer.append(value.clone(), log).unwrap();
                if log { console.push(value) } else { text.push(value) }
            }
            let last = if last_is_console { &mut console } else { &mut text };
            last.push(String::new());
            let mut groups = Vec::new();
            if !text.is_empty() { groups.push(text.join("\n")); }
            if !console.is_empty() { groups.push(format!("<console_output>\n{}\n</console_output>", console.join("\n"))); }
            let padding = MAX_OUTPUT_BYTES - groups.join("\n").len() + usize::from(over);
            let added = buffer.append("x".repeat(padding), last_is_console);
            prop_assert_eq!(added.is_err(), over);
            if !over { prop_assert_eq!(buffer.render().len(), MAX_OUTPUT_BYTES); }
        }

        #[test]
        fn completion_preserves_emitted_items(items in prop::collection::vec(".{0,32}", 1..8), fails in any::<bool>()) {
            let values = json!(items);
            let completion = if fails { "throw Error('unfinished')" } else { "return last" };
            let script = format!("const values = {values}; const last = values.pop(); for (const value of values) text(value); {completion};");
            let catalog = serde_json::value::to_raw_value(&json!([])).unwrap();
            let output = evaluate(&script, &catalog).unwrap();
            if fails {
                prop_assert!(output.error.unwrap().contains("unfinished"));
                prop_assert_eq!(output.text, items[..items.len()-1].join("\n"));
            } else {
                prop_assert_eq!(output.error, None);
                prop_assert_eq!(output.text, items.join("\n"));
            }
        }

        #[test]
        fn discovery_respects_catalog_and_limit(
            mask in 0u8..16, query in ".{0,64}", limit in 1usize..9,
        ) {
            let entries: Vec<_> = HELPERS.iter().enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, (name, _, usage))| json!({"name":name,"description":usage}))
                .collect();
            let catalog = serde_json::value::to_raw_value(&entries).unwrap();
            let code = format!(r#"
                const query = {}, limit = {limit};
                const names = ALL_TOOLS.map(tool => tool.name);
                for (const q of [query, "offset", ...names]) {{
                    const hits = searchTools(q, {{limit}});
                    if (hits.length > limit || hits.some(hit => !names.includes(hit.name)))
                        throw Error("invalid result set");
                    if (names.includes(q) && hits[0]?.name !== q)
                        throw Error("exact name did not rank first");
                    for (const hit of hits) {{
                        if (describeTool(hit.name) !== hit.description) throw Error("metadata mismatch");
                    }}
                }}
                text(names);
            "#, json!(query));
            let output = evaluate(&code, &catalog).unwrap();
            let names: Vec<_> = entries.iter().map(|tool| &tool["name"]).collect();
            prop_assert_eq!(output.error, None);
            prop_assert_eq!(output.text, serde_json::to_string(&names).unwrap());
        }
    }
}
