// The words statechart charts ControlSocket in: what a person debugging the
// canvas cares about, which is whether the child has every line the host sent.

const size = (set) => Object.keys(set ?? {}).length;

// The configs' N: the host has sent every line it will.
const N = 4;

export const title = "Canvas control socket: does every line reach the child?";

export const state = (v) => {
  if (v.skipped) return "a line was skipped";
  if (v.twice) return "a line was applied twice";
  if (v.sent === 0) return "nothing sent";
  if (v.applied === v.sent && v.kept > v.sent) return "child has every line, and the host knows";
  if (v.applied === v.sent) return "child has every line";
  if (size(v.flight) > 0) return "a post on its way";
  if (v.calls > 0) return "a post waiting its turn";
  return v.sent === N
    ? "lines kept, and the host posts no more"
    : "lines kept until the host sends again";
};

export const group = (v) =>
  v.skipped || v.twice ? "broken" : v.applied === v.sent || v.sent === 0 ? "settled" : "moving";

export const colors = { broken: "pink", settled: "teal", moving: "yellow" };

export const step = (action) => {
  switch (action) {
    case "HostSends":
      return "the host sends lines";
    case "PostBegins":
      return "a post begins";
    case "SomeChildTakes":
      return "the child takes a post and applies it";
    case "SomeAnswerArrives":
      return "the answer reaches the host";
    case "SomeAnswerLost":
      return "a post goes unanswered";
    default:
      return null;
  }
};
