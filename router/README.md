# Router model

The on-device router model turns a plain-English request into one function call. It is
FunctionGemma 270M (Gemma 3 270M tuned for function calls, Gemma licence), fine-tuned on 57 request
types. The Rust helper `vaanam-router` runs it on the CPU and locks the decoder to the call grammar.

All commands below run from the repository root.

## 1. Get the base model

Download FunctionGemma 270M (Gemma licence) and unpack it into `router/base/`. It must contain
`config.json`, `tokenizer.json` and `model.safetensors`.

## 2. Generate the data

```
router/.venv/bin/python router/gen_data.py --split-from router/data
```

This keeps the split stable in `router/split.json`. It needs the local model endpoint only when the
template cache is missing.

## 3. Train

Round 1:

```
router/.venv/bin/python router/train.py --data router/data/train.jsonl --eval router/data/test.jsonl --out router/out/run1 --epochs 1 --batch 16 --lr 1e-4 --threads 4 --eval-every 150 --eval-n 160
```

Round 2, started from round 1 at half the learning rate:

```
router/.venv/bin/python router/train.py --data router/data/train.jsonl --eval router/data/test.jsonl --out router/out/run2 --epochs 1 --batch 16 --lr 5e-5 --threads 4 --eval-every 150 --eval-n 160 --base router/out/run1/last
```

## 4. Export

```
router/.venv/bin/python router/export.py --model router/out/run2/last --out router/out/final --dtype f16
```

## 5. Build the helper

```
cd rust/router && cargo build --release
```

## 6. Check

```
rust/router/target/release/vaanam-router --model router/out/final --bench router/human/human3.jsonl
```

## 7. Install

```
./install.sh
```

## Check sets

`router/human/` holds the hand-made check sets: `human.jsonl` (169 requests), `human2.jsonl` (153
requests) and `human3.jsonl` (135 requests, the final exam, written before round 2). They are scored
by `vaanam-router --bench FILE` and are never used for training.

Rule: never quote check-set lines to the model that writes the training data. The first set leaked
that way.
