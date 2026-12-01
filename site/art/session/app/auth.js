const users = new Map([
  ["ada@example.com", { password: "correct horse", locked: false }],
  ["bob@example.com", { password: "battery staple", locked: true }],
]);

/** "ok", "wrong" or "locked". */
export function checkPassword(email, password) {
  const user = users.get(email);
  if (!user || user.password !== password) return "wrong";
  return user.locked ? "locked" : "ok";
}
