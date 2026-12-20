"""Evaluate the Vaanam command router model on a JSONL test set."""

import argparse
import copy
import json
import sys
import time

import torch
from transformers import AutoModelForCausalLM, AutoTokenizer

import schema


DEV_DECL = "You are a model that can do function calling with the following functions"
STOP_STRINGS = ["<end_function_call>", "<end_of_turn>"]
MAX_NEW_TOKENS = 40


def load(model_dir, threads=4):
    """Load the model and tokenizer from a local directory."""
    torch.set_num_threads(int(threads))
    tok = AutoTokenizer.from_pretrained(model_dir, local_files_only=True)
    if tok.pad_token is None:
        tok.pad_token = tok.eos_token or tok.unk_token
    model = AutoModelForCausalLM.from_pretrained(
        model_dir, local_files_only=True, torch_dtype=torch.float32
    )
    model.eval()
    model.config.pad_token_id = tok.pad_token_id
    return model, tok


def _stop_ids(tok):
    ids = set()
    for s in STOP_STRINGS:
        tid = tok.convert_tokens_to_ids(s)
        if tid is not None and tid != tok.unk_token_id:
            ids.add(tid)
    if tok.eos_token_id is not None:
        ids.add(tok.eos_token_id)
    return ids


def _trim_stop(text, stops):
    earliest = None
    for s in stops:
        idx = text.find(s)
        if idx != -1:
            end = idx + len(s)
            if earliest is None or end < earliest:
                earliest = end
    if earliest is not None:
        text = text[:earliest]
    return text.strip()


def _tools_schema():
    tools = []
    for f in schema.FUNCTIONS:
        props = {arg: {"type": "string"} for arg in f["args"]}
        tools.append({
            "type": "function",
            "function": {
                "name": f["name"],
                "description": f["desc"],
                "parameters": {
                    "type": "object",
                    "properties": props,
                    "required": list(f["args"]),
                },
            },
        })
    return tools


def _declaration_parts(tok):
    """Return (prefix, suffix) around the user request for the stock model."""
    tools = _tools_schema()
    placeholder = "__VAANAM_REQUEST__"
    messages = [
        {"role": "developer", "content": DEV_DECL},
        {"role": "user", "content": placeholder},
    ]
    full = None
    for role in ("developer", "system"):
        messages[0]["role"] = role
        try:
            full = tok.apply_chat_template(
                messages, tools=tools, tokenize=False, add_generation_prompt=True
            )
            break
        except Exception:
            full = None
    if full is None:
        # Manual fallback: Gemma-style turns with tools as JSON.
        tools_json = json.dumps(tools, ensure_ascii=True)
        full = (
            "<bos><start_of_turn>developer\n"
            + DEV_DECL + "\n" + tools_json
            + "<end_of_turn>\n<start_of_turn>user\n"
            + placeholder
            + "<end_of_turn>\n<start_of_turn>model\n"
        )
    prefix, sep, suffix = full.partition(placeholder)
    if not sep:
        prefix = full
        suffix = ""
    return prefix, suffix


def generate_calls(model, tok, texts, batch, declarations=False,
                   prefix_text=None, suffix_text=""):
    """Greedy-generate raw output strings for a list of prompts."""
    if not texts:
        return []
    stops = STOP_STRINGS
    stop_ids = _stop_ids(tok)
    stop_list = list(stop_ids) if stop_ids else None
    results = []

    if declarations:
        prefix_ids = tok(prefix_text, add_special_tokens=False, return_tensors="pt").input_ids
        if tok.bos_token_id is not None and prefix_ids[0, 0].item() != tok.bos_token_id:
            prefix_ids = torch.cat(
                [torch.tensor([[tok.bos_token_id]]), prefix_ids], dim=1
            )
        with torch.inference_mode():
            out = model(input_ids=prefix_ids, use_cache=True)
        base_past = out.past_key_values
        prefix_len = prefix_ids.shape[1]
        for text in texts:
            row_ids = tok(text + suffix_text, add_special_tokens=False,
                          return_tensors="pt").input_ids
            if row_ids.shape[1] == 0:
                results.append("")
                continue
            past = copy.deepcopy(base_past)
            attention_mask = torch.ones(
                (1, prefix_len + row_ids.shape[1]), dtype=torch.long
            )
            with torch.inference_mode():
                out = model(
                    input_ids=row_ids,
                    past_key_values=past,
                    attention_mask=attention_mask,
                    use_cache=True,
                )
                past = out.past_key_values
                logits = out.logits[:, -1, :]
                generated = []
                for _ in range(MAX_NEW_TOKENS):
                    next_id = torch.argmax(logits, dim=-1, keepdim=True)
                    generated.append(next_id.item())
                    if next_id.item() in stop_ids:
                        break
                    attention_mask = torch.cat(
                        [attention_mask, torch.ones((1, 1), dtype=torch.long)], dim=1
                    )
                    out = model(
                        input_ids=next_id,
                        past_key_values=past,
                        attention_mask=attention_mask,
                        use_cache=True,
                    )
                    past = out.past_key_values
                    logits = out.logits[:, -1, :]
            raw = tok.decode(generated, skip_special_tokens=False)
            results.append(_trim_stop(raw, stops))
        return results

    old_side = tok.padding_side
    tok.padding_side = "left"
    try:
        for i in range(0, len(texts), batch):
            chunk = texts[i:i + batch]
            ids_list = []
            for t in chunk:
                ids = tok(t, add_special_tokens=False).input_ids
                if tok.bos_token_id is not None:
                    ids = [tok.bos_token_id] + ids
                ids_list.append(ids)
            max_len = max(len(x) for x in ids_list)
            pad_id = tok.pad_token_id if tok.pad_token_id is not None else 0
            input_ids = torch.full((len(ids_list), max_len), pad_id, dtype=torch.long)
            attention_mask = torch.zeros((len(ids_list), max_len), dtype=torch.long)
            for j, ids in enumerate(ids_list):
                input_ids[j, max_len - len(ids):] = torch.tensor(ids, dtype=torch.long)
                attention_mask[j, max_len - len(ids):] = 1
            with torch.inference_mode():
                kwargs = dict(
                    input_ids=input_ids,
                    attention_mask=attention_mask,
                    max_new_tokens=MAX_NEW_TOKENS,
                    do_sample=False,
                    use_cache=True,
                    pad_token_id=pad_id,
                )
                if stop_list is not None:
                    kwargs["eos_token_id"] = stop_list
                out = model.generate(**kwargs)
            gen = out[:, max_len:]
            for row in gen:
                raw = tok.decode(row, skip_special_tokens=False)
                results.append(_trim_stop(raw, stops))
    finally:
        tok.padding_side = old_side
    return results


def _load_jsonl(path, limit=None):
    rows = []
    with open(path, "r", encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            try:
                rows.append(json.loads(line))
            except Exception:
                rows.append({"text": "", "call": ""})
            if limit and len(rows) >= limit:
                break
    return rows


def _gold_call(row):
    try:
        return schema.parse_call(row.get("call", ""))
    except Exception:
        return None


def _pred_call(raw):
    try:
        return schema.parse_call(raw)
    except Exception:
        return None


def _name(call):
    if call is None:
        return "none"
    try:
        return call[0]
    except Exception:
        return "none"


def evaluate(model, tok, rows, batch, declarations=False):
    texts = []
    for row in rows:
        text = row.get("text", "")
        if declarations:
            texts.append(text)
        else:
            texts.append(schema.build_prompt(text))

    prefix_text = None
    suffix_text = ""
    if declarations:
        prefix_text, suffix_text = _declaration_parts(tok)

    t0 = time.time()
    raws = generate_calls(
        model, tok, texts, batch,
        declarations=declarations,
        prefix_text=prefix_text,
        suffix_text=suffix_text,
    )
    elapsed = time.time() - t0

    n = len(rows)
    exact = 0
    fn = 0
    args_given_fn = 0
    fn_correct = 0
    per_func = {}
    confusions = {}
    per_style = {}
    fails = []

    for row, raw in zip(rows, raws):
        gold = _gold_call(row)
        pred = _pred_call(raw)
        gold_name = _name(gold)
        pred_name = _name(pred)
        is_exact = schema.same_call(gold, pred)
        is_fn = (gold is not None and pred is not None and gold_name == pred_name)
        if is_exact:
            exact += 1
        if is_fn:
            fn += 1
            fn_correct += 1
            if is_exact:
                args_given_fn += 1
        if gold_name != pred_name:
            key = gold_name + " -> " + pred_name
            confusions[key] = confusions.get(key, 0) + 1
        if not is_exact:
            fails.append({
                "text": row.get("text", ""),
                "gold": row.get("call", ""),
                "raw": raw,
            })
        pf = per_func.setdefault(gold_name, [0, 0, 0])
        pf[0] += 1
        if is_exact:
            pf[1] += 1
        if is_fn:
            pf[2] += 1
        style = row.get("style")
        if style is not None:
            ps = per_style.setdefault(style, [0, 0])
            ps[0] += 1
            if is_exact:
                ps[1] += 1

    exact_rate = exact / n if n else 0.0
    fn_rate = fn / n if n else 0.0
    args_rate = args_given_fn / fn_correct if fn_correct else 0.0
    ms_per_row = (elapsed / n * 1000.0) if n else 0.0

    print("ROWS %d  EXACT %.3f  FN %.3f  ARGS-GIVEN-FN %.3f  ms/row %.1f" % (
        n, exact_rate, fn_rate, args_rate, ms_per_row
    ))

    print("\nPer function (sorted by exact ascending):")
    print("%-22s %6s %8s %8s" % ("function", "rows", "exact", "fn"))
    for name, (cnt, ex, f) in sorted(per_func.items(), key=lambda kv: (kv[1][1] / kv[1][0] if kv[1][0] else 0.0, kv[0])):
        print("%-22s %6d %8.3f %8.3f" % (
            name, cnt, ex / cnt if cnt else 0.0, f / cnt if cnt else 0.0
        ))

    print("\nTop confusions:")
    for key, cnt in sorted(confusions.items(), key=lambda kv: (-kv[1], kv[0]))[:12]:
        print("%s: %d" % (key, cnt))

    if per_style:
        print("\nExact per style:")
        for style, (cnt, ex) in sorted(per_style.items()):
            print("%-22s %6d %8.3f" % (style, cnt, ex / cnt if cnt else 0.0))
    else:
        print("\nExact per style: (no style field)")

    return fails


def main(argv=None):
    ap = argparse.ArgumentParser(description="Evaluate the Vaanam router model.")
    ap.add_argument("--model", required=True, help="model directory")
    ap.add_argument("--data", help="JSONL test file")
    ap.add_argument("--limit", type=int, default=0, help="evaluate only the first N rows")
    ap.add_argument("--batch", type=int, default=16, help="generation batch size")
    ap.add_argument("--threads", type=int, default=4, help="CPU threads")
    ap.add_argument("--fails", help="write failed rows to this JSONL file")
    ap.add_argument("--declarations", action="store_true",
                    help="use the stock model with tool declarations")
    ap.add_argument("--text", help="evaluate a single request line")
    args = ap.parse_args(argv)

    try:
        model, tok = load(args.model, args.threads)
    except Exception as exc:
        print("load failed: %s" % exc, file=sys.stderr)
        return 1

    if args.text is not None:
        if args.declarations:
            prefix, suffix = _declaration_parts(tok)
            t0 = time.time()
            raws = generate_calls(
                model, tok, [args.text], 1,
                declarations=True, prefix_text=prefix, suffix_text=suffix
            )
            elapsed = (time.time() - t0) * 1000.0
        else:
            prompt = schema.build_prompt(args.text)
            t0 = time.time()
            raws = generate_calls(model, tok, [prompt], 1)
            elapsed = (time.time() - t0) * 1000.0
        raw = raws[0] if raws else ""
        print("RAW: %s" % raw)
        print("PARSED: %r" % (_pred_call(raw),))
        print("TIME: %.1f ms" % elapsed)
        return 0

    if not args.data:
        print("--data is required unless --text is given", file=sys.stderr)
        return 2

    rows = _load_jsonl(args.data, args.limit if args.limit > 0 else None)
    if not rows:
        print("no rows to evaluate", file=sys.stderr)
        return 1

    fails = evaluate(model, tok, rows, args.batch, declarations=args.declarations)

    if args.fails:
        try:
            with open(args.fails, "w", encoding="utf-8") as f:
                for item in fails:
                    f.write(json.dumps(item, ensure_ascii=True) + "\n")
        except Exception as exc:
            print("could not write fails: %s" % exc, file=sys.stderr)

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
