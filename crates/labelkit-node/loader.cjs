'use strict';

let binding;
if (process.platform === 'darwin' && process.arch === 'arm64') {
  binding = require('./labelkit.darwin-arm64.node');
} else if (process.platform === 'linux' && process.report.getReport().header.glibcVersionRuntime) {
  if (process.arch === 'arm64') binding = require('./labelkit.linux-arm64-gnu.node');
  if (process.arch === 'x64') binding = require('./labelkit.linux-x64-gnu.node');
}
if (!binding) {
  throw new Error(`labelkit-print: unsupported ${process.platform}-${process.arch}; requires macOS arm64 or Linux arm64/x64 with glibc 2.28+`);
}
