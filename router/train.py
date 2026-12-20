#!/usr/bin/env python3
"""Fine-tune the Vaanam command router model on CPU (plain PyTorch loop)."""

import argparse
import copy
import json
import math
import os
import sys
import time

import torch
from transformers import AutoModelForCausalLM, AutoTokenizer

import schema


DEFAULT_BASE = "~/.cache/vaanam/models/functiongemma-270m-it"
STOP_STRINGS = ("<end_function_call>", "<end_of_turn>")
LORA_TARGETS = [
    "q_proj", "k_proj", "v_proj", "o_proj",
    "gate_proj", "up_proj", "down_proj",
]


def log(msg):
    print(msg, flush=True)


def warn(msg):
    print(msg, file=sys.stderr, flush=True)


def load_jsonl(path, limit=None):
    rows = []
    try:
        with open(path, "r", encoding="utf-8") as fh:
            for line in fh:
                line = line.strip()
                if not line:
                    continue
                try:
                    row = json.loads(line)
                except Exception as exc:
                    warn("bad json line in %s: %s" % (path, exc))
                    continue
                if not isinstance(row, dict) or "text" not in row or "call" not in row:
                    warn("bad row in %s: missing text/call" % path)
                    continue
                rows.append(row)
                if limit is not None and limit > 0 and len(rows) >= limit:
                    break
    except OSError as exc:
        warn("cannot read %s: %s" % (path, exc))
    return rows


def load_eval_rows(path, limit=None):
    rows = []
    try:
        with open(path, "r", encoding="utf-8") as fh:
            for line in fh:
                line = line.strip()
                if not line:
                    continue
                try:
                    row = json.loads(line)
                except Exception as exc:
                    warn("bad json line in %s: %s" % (path, exc))
                    rows.append({"text": "", "call": "", "bad": True})
                    continue
                if not isinstance(row, dict) or "text" not in row or "call" not in row:
                    warn("bad row in %s: missing text/call" % path)
                    rows.append({"text": "", "call": "", "bad": True})
                    continue
                rows.append(row)
                if limit is not None and limit > 0 and len(rows) >= limit:
                    break
    except OSError as exc:
        warn("cannot read %s: %s" % (path, exc))
    return rows


def get_bos_id(tokenizer):
    if tokenizer.bos_token_id is not None:
        return int(tokenizer.bos_token_id)
    if tokenizer.eos_token_id is not None:
        return int(tokenizer.eos_token_id)
    return 0


def get_pad_id(tokenizer):
    if tokenizer.pad_token_id is not None:
        return int(tokenizer.pad_token_id)
    if tokenizer.eos_token_id is not None:
        return int(tokenizer.eos_token_id)
    return 0


def tokenize_example(tokenizer, text, call, max_len, bos_id):
    answer = call + "<end_of_turn>"
    answer_ids = tokenizer(answer, add_special_tokens=False)["input_ids"]
    budget = max_len - 1 - len(answer_ids)
    if budget < 0:
        budget = 0

    prompt_ids = tokenizer(schema.build_prompt(text), add_special_tokens=False)["input_ids"]
    if len(prompt_ids) > budget:
        lo, hi = 0, len(text)
        best = 0
        best_ids = tokenizer(schema.build_prompt(""), add_special_tokens=False)["input_ids"]
        while lo <= hi:
            mid = (lo + hi) // 2
            cand_ids = tokenizer(schema.build_prompt(text[:mid]), add_special_tokens=False)["input_ids"]
            if len(cand_ids) <= budget:
                best = mid
                best_ids = cand_ids
                lo = mid + 1
            else:
                hi = mid - 1
        prompt_ids = best_ids
        if len(prompt_ids) > budget:
            prompt_ids = prompt_ids[:budget]

    ids = [bos_id] + prompt_ids + answer_ids
    labels = [-100] * (1 + len(prompt_ids)) + answer_ids
    return ids, labels


def build_examples(tokenizer, rows, max_len, bos_id):
    examples = []
    for row in rows:
        try:
            ids, labels = tokenize_example(tokenizer, row["text"], row["call"], max_len, bos_id)
            examples.append((ids, labels))
        except Exception as exc:
            warn("tokenize failed: %s" % exc)
    return examples


def make_batches(examples, batch_size, rng):
    indices = list(range(len(examples)))
    indices.sort(key=lambda i: len(examples[i][0]))
    chunk_size = batch_size * 50
    batches = []
    for start in range(0, len(indices), chunk_size):
        chunk = indices[start:start + chunk_size]
        rng.shuffle(chunk)
        for i in range(0, len(chunk), batch_size):
            batches.append(chunk[i:i + batch_size])
    rng.shuffle(batches)
    return batches


def collate(batch_indices, examples, pad_id):
    max_len = max(len(examples[i][0]) for i in batch_indices)
    bsz = len(batch_indices)
    input_ids = torch.full((bsz, max_len), pad_id, dtype=torch.long)
    attention_mask = torch.zeros((bsz, max_len), dtype=torch.long)
    labels = torch.full((bsz, max_len), -100, dtype=torch.long)
    for row, idx in enumerate(batch_indices):
        ids, lab = examples[idx]
        length = len(ids)
        input_ids[row, :length] = torch.tensor(ids, dtype=torch.long)
        attention_mask[row, :length] = 1
        labels[row, :length] = torch.tensor(lab, dtype=torch.long)
    return input_ids, attention_mask, labels


def stop_sequences(tokenizer):
    seqs = []
    for text in STOP_STRINGS:
        ids = tokenizer(text, add_special_tokens=False)["input_ids"]
        if ids:
            seqs.append(ids)
    return seqs


def generate_texts(model, tokenizer, prompts, batch_size, max_new_tokens, pad_id, bos_id, stop_seqs):
    model.eval()
    old_side = tokenizer.padding_side
    tokenizer.padding_side = "left"
    results = []
    try:
        for start in range(0, len(prompts), batch_size):
            batch_prompts = prompts[start:start + batch_size]
            id_lists = []
            for prompt in batch_prompts:
                ids = [bos_id] + tokenizer(prompt, add_special_tokens=False)["input_ids"]
                id_lists.append(ids)
            max_len = max(len(x) for x in id_lists)
            bsz = len(id_lists)
            input_ids = torch.full((bsz, max_len), pad_id, dtype=torch.long)
            attention_mask = torch.zeros((bsz, max_len), dtype=torch.long)
            for i, ids in enumerate(id_lists):
                length = len(ids)
                input_ids[i, max_len - length:] = torch.tensor(ids, dtype=torch.long)
                attention_mask[i, max_len - length:] = 1

            generated = [[] for _ in range(bsz)]
            stop_len = [None] * bsz
            done = [False] * bsz
            past = None
            cur_input = input_ids
            cur_mask = attention_mask

            for _ in range(max_new_tokens):
                with torch.inference_mode():
                    out = model(
                        input_ids=cur_input,
                        attention_mask=cur_mask,
                        past_key_values=past,
                        use_cache=True,
                    )
                logits = out.logits[:, -1, :]
                next_tokens = torch.argmax(logits, dim=-1)
                past = out.past_key_values

                new_tokens = []
                for i in range(bsz):
                    if done[i]:
                        tok = pad_id
                    else:
                        tok = int(next_tokens[i].item())
                        generated[i].append(tok)
                        for seq in stop_seqs:
                            if len(generated[i]) >= len(seq) and generated[i][-len(seq):] == seq:
                                done[i] = True
                                stop_len[i] = len(generated[i])
                                break
                    new_tokens.append(tok)

                if all(done):
                    break
                cur_input = torch.tensor(new_tokens, dtype=torch.long).unsqueeze(1)
                cur_mask = torch.cat([cur_mask, torch.ones((bsz, 1), dtype=torch.long)], dim=1)

            for i in range(bsz):
                ids = generated[i]
                if stop_len[i] is not None:
                    ids = ids[:stop_len[i]]
                results.append(tokenizer.decode(ids, skip_special_tokens=False))
            del past
    finally:
        tokenizer.padding_side = old_side
        model.train()
    return results


def run_eval(model, tokenizer, eval_rows, batch_size, max_new_tokens, pad_id, bos_id, stop_seqs):
    if not eval_rows:
        return 0.0, 0.0, 0, []
    prompts = []
    for row in eval_rows:
        if row.get("bad"):
            prompts.append("")
        else:
            prompts.append(schema.build_prompt(row["text"]))
    raw_outputs = generate_texts(
        model, tokenizer, prompts, batch_size, max_new_tokens, pad_id, bos_id, stop_seqs
    )
    exact = 0
    fn = 0
    for row, raw in zip(eval_rows, raw_outputs):
        if row.get("bad"):
            continue
        pred = schema.parse_call(raw)
        gold = schema.parse_call(row["call"])
        if schema.same_call(pred, gold):
            exact += 1
        if pred is not None and gold is not None and pred[0] == gold[0]:
            fn += 1
    total = len(eval_rows)
    return exact / total, fn / total, total, raw_outputs


def freeze_embeddings(model):
    try:
        emb = model.get_input_embeddings()
        if emb is not None and emb.weight is not None:
            emb.weight.requires_grad_(False)
    except Exception:
        pass
    try:
        head = model.get_output_embeddings()
        if head is not None and head.weight is not None:
            head.weight.requires_grad_(False)
    except Exception:
        pass


def apply_lora(model, rank):
    from peft import LoraConfig, get_peft_model

    config = LoraConfig(
        r=rank,
        lora_alpha=2 * rank,
        lora_dropout=0.05,
        bias="none",
        task_type="CAUSAL_LM",
        target_modules=LORA_TARGETS,
    )
    return get_peft_model(model, config)


def save_plain(model, tokenizer, path):
    os.makedirs(path, exist_ok=True)
    try:
        if hasattr(model, "merge_and_unload"):
            merged = copy.deepcopy(model).merge_and_unload()
            merged.save_pretrained(path, safe_serialization=True)
        else:
            model.save_pretrained(path, safe_serialization=True)
        tokenizer.save_pretrained(path)
        return True
    except Exception as exc:
        warn("save failed to %s: %s" % (path, exc))
        return False


def lr_factor(step, total_steps, warmup_steps):
    if total_steps <= 0:
        return 1.0
    if step < warmup_steps:
        return float(step + 1) / float(max(1, warmup_steps))
    progress = float(step - warmup_steps) / float(max(1, total_steps - warmup_steps))
    progress = min(1.0, max(0.0, progress))
    return 0.1 + 0.9 * 0.5 * (1.0 + math.cos(math.pi * progress))


def main():
    parser = argparse.ArgumentParser(description="Fine-tune the Vaanam router model on CPU.")
    parser.add_argument("--data", required=True)
    parser.add_argument("--eval", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--base", default=DEFAULT_BASE)
    parser.add_argument("--epochs", type=float, default=1.0)
    parser.add_argument("--batch", type=int, default=16)
    parser.add_argument("--lr", type=float, default=1e-4)
    parser.add_argument("--max-len", type=int, default=80)
    parser.add_argument("--threads", type=int, default=4)
    parser.add_argument("--train-embeddings", action="store_true")
    parser.add_argument("--lora", type=int, default=0)
    parser.add_argument("--eval-every", type=int, default=150)
    parser.add_argument("--eval-n", type=int, default=150)
    parser.add_argument("--limit", type=int, default=0)
    parser.add_argument("--resume", action="store_true")
    args = parser.parse_args()

    torch.set_num_threads(max(1, args.threads))
    base_dir = os.path.expanduser(args.base)
    out_dir = os.path.abspath(args.out)
    os.makedirs(out_dir, exist_ok=True)
    last_dir = os.path.join(out_dir, "last")
    best_dir = os.path.join(out_dir, "best")

    train_rows = load_jsonl(args.data, args.limit if args.limit > 0 else None)
    if not train_rows:
        warn("no training rows")
        return 1
    eval_rows = load_eval_rows(args.eval, args.eval_n if args.eval_n > 0 else None)
    if not eval_rows:
        warn("no eval rows")
        return 1

    tokenizer = AutoTokenizer.from_pretrained(base_dir, local_files_only=True)
    bos_id = get_bos_id(tokenizer)
    pad_id = get_pad_id(tokenizer)
    tokenizer.pad_token_id = pad_id
    tokenizer.padding_side = "right"

    model_path = base_dir
    if args.resume and os.path.isdir(last_dir):
        model_path = last_dir
    model = AutoModelForCausalLM.from_pretrained(
        model_path,
        local_files_only=True,
        torch_dtype=torch.float32,
    )
    model.config.pad_token_id = pad_id

    if args.lora > 0:
        model = apply_lora(model, args.lora)
    else:
        if not args.train_embeddings:
            freeze_embeddings(model)

    trainable = [p for p in model.parameters() if p.requires_grad]
    if not trainable:
        warn("no trainable parameters")
        return 1
    optimizer = torch.optim.AdamW(trainable, lr=args.lr, weight_decay=0.01)

    examples = build_examples(tokenizer, train_rows, args.max_len, bos_id)
    if not examples:
        warn("no tokenized examples")
        return 1
    log("train rows=%d eval rows=%d examples=%d" % (len(train_rows), len(eval_rows), len(examples)))

    steps_per_epoch = max(1, math.ceil(len(examples) / max(1, args.batch)))
    total_steps = max(1, int(math.ceil(args.epochs * steps_per_epoch)))
    warmup_steps = int(0.05 * total_steps)
    stop_seqs = stop_sequences(tokenizer)

    rng = torch.Generator()
    rng.manual_seed(1234)
    import random
    py_rng = random.Random(1234)

    step = 0
    best_exact = -1.0
    losses = []
    start_time = time.time()
    last_log_time = start_time
    last_log_step = 0
    interrupted = False

    def do_eval(current_step):
        nonlocal best_exact
        t0 = time.time()
        exact, fn, n, _ = run_eval(
            model, tokenizer, eval_rows, args.batch, 40, pad_id, bos_id, stop_seqs
        )
        elapsed = time.time() - t0
        log("EVAL step=%d exact=%.3f fn=%.3f (%d rows, %.0f s)" % (
            current_step, exact, fn, n, elapsed
        ))
        if exact > best_exact:
            best_exact = exact
            save_plain(model, tokenizer, best_dir)
        return exact

    try:
        while step < total_steps:
            batches = make_batches(examples, args.batch, py_rng)
            for batch_indices in batches:
                if step >= total_steps:
                    break
                input_ids, attention_mask, labels = collate(batch_indices, examples, pad_id)
                outputs = model(
                    input_ids=input_ids,
                    attention_mask=attention_mask,
                    labels=labels,
                )
                loss = outputs.loss
                loss.backward()
                torch.nn.utils.clip_grad_norm_(trainable, 1.0)
                factor = lr_factor(step, total_steps, warmup_steps)
                for group in optimizer.param_groups:
                    group["lr"] = args.lr * factor
                optimizer.step()
                optimizer.zero_grad(set_to_none=True)
                step += 1
                losses.append(float(loss.detach().item()))
                if len(losses) > 10:
                    losses.pop(0)

                if step % 10 == 0:
                    now = time.time()
                    mean_loss = sum(losses) / len(losses)
                    sec_per_step = (now - last_log_time) / max(1, step - last_log_step)
                    eta_min = (total_steps - step) * sec_per_step / 60.0
                    log("step %d/%d loss=%.4f sec/step=%.2f eta=%.1f min" % (
                        step, total_steps, mean_loss, sec_per_step, eta_min
                    ))
                    last_log_time = now
                    last_log_step = step

                if args.eval_every > 0 and step % args.eval_every == 0:
                    do_eval(step)
    except KeyboardInterrupt:
        interrupted = True
        log("interrupted at step %d" % step)

    if not interrupted:
        do_eval(step)

    save_plain(model, tokenizer, last_dir)
    minutes = (time.time() - start_time) / 60.0
    log("DONE best_exact=%.3f steps=%d minutes=%.1f" % (best_exact, step, minutes))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
