# Rust tools

Two crates live here. Both use GTK 4, VTE and candle, and both are built with cargo.

- `rust/router` - `vaanam-router`, the on-device router helper (candle, pure CPU, no GTK).
- `rust/spike` - `vaanam-spike`, the first window spike: GTK 4, VTE and one shader.

## Build

```
sudo apt install libgtk-4-dev libvte-2.91-gtk4-dev
cd rust/router && cargo build --release
cd ../spike && cargo build --release
```

## vaanam-router

```
vaanam-router --model DIR
vaanam-router --model DIR "text request"
vaanam-router --model DIR --bench FILE [--limit N] [--fails FILE] [--no-value-rules]
vaanam-router --model DIR --serve
vaanam-router --model DIR --loose
vaanam-router --model DIR --threads N
vaanam-router --model DIR --mem-report
vaanam-router --model DIR --verbose
```

## vaanam-spike

```
vaanam-spike --seconds N --fps N --shader NAME --no-term --no-bg
vaanam-spike --shot PATH --shot-at S
vaanam-spike --exec CMD
```
