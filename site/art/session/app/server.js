import { createServer } from "node:http";
import { readFileSync } from "node:fs";
import { randomUUID } from "node:crypto";
import { checkPassword } from "./auth.js";

const form = readFileSync(new URL("./views/login.html", import.meta.url), "utf8");
const sessions = new Map();

createServer(async (request, response) => {
  if (request.method !== "POST") return response.end(form);

  const body = new URLSearchParams(await text(request));
  const result = checkPassword(body.get("email"), body.get("password"));
  if (result === "wrong") return response.end(form);
  if (result === "locked") return response.writeHead(423).end("This account is locked.");

  const id = randomUUID();
  sessions.set(id, body.get("email"));
  response.setHeader("set-cookie", `session=${id}; HttpOnly; Path=/`);
  response.end("Signed in.");
}).listen(3000);

const text = async (request) => { let all = ""; for await (const part of request) all += part; return all; };
