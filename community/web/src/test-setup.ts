import "@testing-library/jest-dom/vitest";
import { afterEach } from "vitest";
import { resetAvatars } from "./lib/avatars";

afterEach(resetAvatars);
