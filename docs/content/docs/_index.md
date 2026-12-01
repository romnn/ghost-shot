---
title: Documentation
description: How to capture files and running programs with ghost-shot, drive them with scenarios, configure the image, and fix what goes wrong.
toc: false
---

# Documentation

The [README](https://github.com/romnn/ghost-shot#readme) shows how to install `ghost-shot`, one
example of each feature, and every option. These pages go into the details.

- **[Getting started]({{< ref "getting-started.md" >}})**: from installing `ghost-shot` to a light
  and a dark image of a file, a command and a full-screen program.
- **[Capturing a running command]({{< ref "running-commands.md" >}})**: what the command sees,
  how the image's size is found, when a capture ends, and why one hangs or fails.
- **[Writing scenarios]({{< ref "scenarios.md" >}})**: what each step does, when the screen counts
  as settled, and a worked example that drives `less`.
- **[Configuration files]({{< ref "configuration.md" >}})**: the presets, your own config, options
  per theme variant, and which value wins when several set one.
- **[Themes]({{< ref "themes.md" >}})**: picking a theme, a dark and a light image from one run,
  how the images are named, and writing your own theme file.
- **[Fonts and missing characters]({{< ref "fonts.md" >}})**: the built-in families, the fallback
  order, adding fonts for CJK or emoji, and using your own family.
- **[SVG output]({{< ref "svg.md" >}})**: how an SVG differs from the PNG, how viewers show it, and
  what font licenses allow.
- **[Troubleshooting]({{< ref "troubleshooting.md" >}})**: the error messages `ghost-shot` prints,
  what each means, and how to fix it.
