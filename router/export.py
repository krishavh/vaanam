#!/usr/bin/env python3
"""Convert a Hugging Face Gemma 3 checkpoint to F16/BF16/F32 safetensors.

Usage:
    router/.venv/bin/python router/export.py --model DIR --out DIR [--dtype f16|bf16|f32]

Loads the model directory with transformers (local_files_only=True), converts the
weights, saves with save_pretrained(safe_serialization=True) plus the tokenizer,
and prints the size of model.safetensors in MB before and after. The saved
config.json gets top-level rope_theta, rope_local_base_freq and
sliding_window_pattern when they are missing, so older readers work.
"""

import argparse
import json
import os
import sys

import torch


DTYPES = {
    "f16": torch.float16,
    "bf16": torch.bfloat16,
    "f32": torch.float32,
}


def _size_mb(path):
    try:
        return os.path.getsize(path) / (1024.0 * 1024.0)
    except OSError:
        return 0.0


def _safetensors_path(directory):
    p = os.path.join(directory, "model.safetensors")
    if os.path.isfile(p):
        return p
    # fall back to any *.safetensors in the directory
    try:
        for name in sorted(os.listdir(directory)):
            if name.endswith(".safetensors"):
                return os.path.join(directory, name)
    except OSError:
        pass
    return p


def _pick_rope(cfg):
    """Return (rope_theta, rope_local_base_freq, sliding_window_pattern) from a config."""
    theta = getattr(cfg, "rope_theta", None)
    local = getattr(cfg, "rope_local_base_freq", None)
    swp = getattr(cfg, "sliding_window_pattern", None)
    if swp is None:
        swp = getattr(cfg, "_sliding_window_pattern", None)
    rp = getattr(cfg, "rope_parameters", None)
    if isinstance(rp, dict):
        if theta is None:
            theta = rp.get("rope_theta")
        if local is None:
            local = rp.get("rope_local_base_freq")
    return theta, local, swp


def _extract_rope(cfg):
    """Extract rope values from a config, descending into text_config if needed."""
    theta, local, swp = _pick_rope(cfg)
    tc = getattr(cfg, "text_config", None)
    if tc is not None:
        t2, l2, s2 = _pick_rope(tc)
        if theta is None:
            theta = t2
        if local is None:
            local = l2
        if swp is None:
            swp = s2
    return theta, local, swp


def _patch_config(out_dir, theta, local, swp):
    """Ensure top-level rope keys exist in the saved config.json."""
    path = os.path.join(out_dir, "config.json")
    if not os.path.isfile(path):
        return
    try:
        with open(path, "r", encoding="utf-8") as f:
            data = json.load(f)
    except (OSError, ValueError) as exc:
        print("export: cannot read config.json: %s" % exc, file=sys.stderr)
        return

    # If the saved config nests a text_config, pull values from there too.
    src = data
    if isinstance(data.get("text_config"), dict):
        src = data["text_config"]

    rp = src.get("rope_parameters")
    if not isinstance(rp, dict):
        rp = data.get("rope_parameters")
    if not isinstance(rp, dict):
        rp = {}

    if theta is None:
        theta = data.get("rope_theta")
    if theta is None:
        theta = src.get("rope_theta")
    if theta is None:
        theta = rp.get("rope_theta")

    if local is None:
        local = data.get("rope_local_base_freq")
    if local is None:
        local = src.get("rope_local_base_freq")
    if local is None:
        local = rp.get("rope_local_base_freq")

    if swp is None:
        swp = data.get("sliding_window_pattern")
    if swp is None:
        swp = src.get("sliding_window_pattern")
    if swp is None:
        swp = src.get("_sliding_window_pattern")
    if swp is None:
        swp = data.get("_sliding_window_pattern")

    changed = False
    if theta is not None and data.get("rope_theta") is None:
        data["rope_theta"] = theta
        changed = True
    if local is not None and data.get("rope_local_base_freq") is None:
        data["rope_local_base_freq"] = local
        changed = True
    if swp is not None and data.get("sliding_window_pattern") is None:
        data["sliding_window_pattern"] = swp
        changed = True

    if changed:
        try:
            with open(path, "w", encoding="utf-8") as f:
                json.dump(data, f, indent=2)
                f.write("\n")
        except OSError as exc:
            print("export: cannot write config.json: %s" % exc, file=sys.stderr)


def _load_model(model_dir, dtype):
    from transformers import AutoModelForCausalLM, AutoModel

    kwargs = {"local_files_only": True}
    # transformers 5.x prefers `dtype`; older releases use `torch_dtype`.
    try:
        model = AutoModelForCausalLM.from_pretrained(
            model_dir, dtype=dtype, **kwargs
        )
        return model
    except TypeError:
        pass
    except Exception:
        pass
    try:
        model = AutoModelForCausalLM.from_pretrained(
            model_dir, torch_dtype=dtype, **kwargs
        )
        return model
    except Exception:
        pass
    # Last resort: generic auto model.
    try:
        return AutoModel.from_pretrained(model_dir, dtype=dtype, **kwargs)
    except TypeError:
        return AutoModel.from_pretrained(model_dir, torch_dtype=dtype, **kwargs)


def _convert_weights(model, dtype):
    """Move all floating point parameters and buffers to the target dtype."""
    try:
        model.to(dtype=dtype)
    except TypeError:
        model.to(dtype)
    # Some buffers may be non-floating; model.to handles that already.
    return model


def main(argv=None):
    ap = argparse.ArgumentParser(
        description="Convert a Hugging Face Gemma 3 checkpoint to F16/BF16/F32 safetensors."
    )
    ap.add_argument("--model", required=True, help="source Hugging Face model directory")
    ap.add_argument("--out", required=True, help="output directory")
    ap.add_argument(
        "--dtype",
        choices=("f16", "bf16", "f32"),
        default="f16",
        help="target weight dtype (default: f16)",
    )
    args = ap.parse_args(argv)

    model_dir = os.path.abspath(args.model)
    out_dir = os.path.abspath(args.out)
    if not os.path.isdir(model_dir):
        print("export: model directory not found: %s" % model_dir, file=sys.stderr)
        return 2
    os.makedirs(out_dir, exist_ok=True)

    src_st = _safetensors_path(model_dir)
    before_mb = _size_mb(src_st)

    try:
        from transformers import AutoConfig, AutoTokenizer
    except Exception as exc:
        print("export: transformers is not available: %s" % exc, file=sys.stderr)
        return 2

    try:
        config = AutoConfig.from_pretrained(model_dir, local_files_only=True)
    except Exception as exc:
        print("export: cannot load config: %s" % exc, file=sys.stderr)
        return 2

    theta, local, swp = _extract_rope(config)

    dtype = DTYPES[args.dtype]
    try:
        model = _load_model(model_dir, dtype)
    except Exception as exc:
        print("export: cannot load model: %s" % exc, file=sys.stderr)
        return 2

    try:
        _convert_weights(model, dtype)
    except Exception as exc:
        print("export: cannot convert weights: %s" % exc, file=sys.stderr)
        return 2

    try:
        model.save_pretrained(out_dir, safe_serialization=True)
    except Exception as exc:
        print("export: save_pretrained failed: %s" % exc, file=sys.stderr)
        return 2

    # Tokenizer files.
    try:
        tok = AutoTokenizer.from_pretrained(model_dir, local_files_only=True)
        tok.save_pretrained(out_dir)
    except Exception as exc:
        print("export: tokenizer save failed: %s" % exc, file=sys.stderr)

    # Patch config.json so older readers see the rope keys at top level.
    _patch_config(out_dir, theta, local, swp)

    dst_st = _safetensors_path(out_dir)
    after_mb = _size_mb(dst_st)

    print("model.safetensors: %.2f MB -> %.2f MB (%s)" % (before_mb, after_mb, args.dtype))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
