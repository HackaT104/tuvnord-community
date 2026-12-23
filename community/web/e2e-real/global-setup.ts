import { execFileSync } from "node:child_process";

export default async function setup() {
  execFileSync("./e2e-real/stack.sh", ["start"], { stdio: "inherit" });
  return () => {
    execFileSync("./e2e-real/stack.sh", ["stop"], { stdio: "inherit" });
  };
}
