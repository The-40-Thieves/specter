// Ubuntu 24.04 ships a version of Universal Ctags that omits Rust constants.
// Retain native tags where available to preserve their enclosing scope.
function rustConstantFallback(tags) {
  const known = new Set();
  for (const tag of tags) {
    if (tag.kind === "constant") known.add(tag.path + ":" + tag.line_no);
  }

  return (path, lineNo, line) => {
    if (known.has(path + ":" + lineNo)) return;
    return line.match(
      /^\s*(?:pub(?:\([^)]*\))?\s+)?const\s+([a-zA-Z_]\w*)\s*:/,
    )?.[1];
  };
}

module.exports = { rustConstantFallback };
