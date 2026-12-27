import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { Modes } from "./Modes";

afterEach(cleanup);

test("une conversation impossible reste là, désactivée, avec sa raison, et ne s'ouvre pas", () => {
  const onMode = vi.fn();
  render(<Modes mode="terminal" talk="unsupported" onMode={onMode} />);
  const chat = screen.getByRole("radio", { name: "Mode chat" });
  expect(chat.getAttribute("aria-disabled")).toBe("true");
  const reason = document.getElementById(chat.getAttribute("aria-describedby")!.split(" ")[0]!);
  expect(reason?.textContent).toBe("Cet outil ne garde pas de journal que Relay sache lire.");
  fireEvent.click(chat);
  expect(onMode).not.toHaveBeenCalled();
});
