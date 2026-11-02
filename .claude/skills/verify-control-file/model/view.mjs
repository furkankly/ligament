// The words statechart charts ControlFile in: what a person debugging the
// canvas cares about, which is whether the child has every line the host sent.

const length = (seq) => Object.keys(seq ?? {}).length;

// The configs' N: the host has sent every line it will.
const N = 4;

export const title = "Canvas control file: does every line reach the child?";

export const state = (v) => {
  if (v.skipped) return "a line was skipped";
  if (v.sent === 0) return "nothing sent";
  if (v.applied === v.sent) return "child has every line";
  if (length(v.pending) > 0) return "writes still landing";
  if (v.file.hi > v.applied) return "child behind the file";
  return v.sent === N
    ? "lines stranded, and the host sends no more"
    : "lines stranded until the host sends again";
};

export const group = (v) =>
  v.skipped ? "broken" : v.applied === v.sent || v.sent === 0 ? "settled" : "moving";

export const colors = { broken: "pink", settled: "teal", moving: "yellow" };

export const step = (action, from, to) => {
  switch (action) {
    case "HostSends":
      return "the host sends lines";
    case "SomeWriteLands":
      return to.file.hi < from.file.hi ? "an older write lands" : "a write lands";
    case "ChildPolls":
      return "the child reads and applies";
    case "WriteDone":
      return "the write finishes";
    default:
      return null;
  }
};
