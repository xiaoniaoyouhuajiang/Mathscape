import { expect, test } from "@playwright/test";

const offer = {
  goal: "解释方向干预",
  steps: [
    { action: "推导正交分解", readings: ["定义", "定理", "维数练习"].map(label => ({ label, pin: null })) },
    { action: "手算投影", readings: [{ label: "投影公式", pin: { kind: "markdown", artifact_id: "mathscape:artifact/sha256/" + "a".repeat(64), content_hash: "sha256:" + "a".repeat(64), start: 0, end: 6 } }, { label: "三维练习", pin: null }] },
    { action: "核对最小改动前提", readings: [{ label: "最佳逼近", pin: null }] },
  ],
};
const message = "先试试这三步。\n\n```mathscape-route-v1\n" + JSON.stringify(offer) + "\n```";

test.beforeEach(async ({ page }) => {
  await page.goto("/tests/app.html");
  await page.getByRole("button", { name: "展开沙箱对话" }).click();
});

test("explicit suggestion without focus, owner selection, reorder, skip and unavailable reading", async ({ page }) => {
  const dock = page.locator(".sandbox-dock");
  const input = dock.locator(".sandbox-dock-input");
  await page.evaluate(replyText => Object.assign(window.appHarness.sandboxRound, { replyText }), message);
  await input.fill("安排学习路线");
  await input.press("Enter");
  const proposal = dock.locator(".route-offer");
  await expect(proposal.locator("li")).toHaveCount(3);
  await expect(proposal.locator("small")).toHaveCount(6);
  await proposal.getByRole("button").click();
  const editor = dock.locator(".route-editor");
  await editor.getByText("保存路线", { exact: true }).click();
  await expect(editor.getByRole("status")).toContainText("请选择问题");
  const question = dock.locator(".inquiry-inline-text");
  await question.fill("为什么能投影？");
  await question.press("Enter");
  await expect(editor.locator("select").first()).not.toHaveValue("");
  await expect(dock.locator(".route-saved")).toHaveCount(0);
  const middle = editor.locator(".route-step").nth(1);
  await middle.getByLabel("上次尝试").fill("算到内积，符号待查");
  await middle.getByText("下次从这里继续").click();
  await middle.getByText("下移").click();
  await editor.getByText("保存路线", { exact: true }).click();
  const card = dock.locator(".route-saved");
  await expect(card).toHaveCount(1);
  await expect(card.locator("li").last()).toHaveAttribute("aria-current", "step");
  await expect(card.locator("li").last()).toContainText("算到内积");
  await card.getByText(/投影公式/).click();
  await expect(card).toContainText("位置失效");
  await card.getByRole("button", {name:"编辑路线",exact:true}).click();
  await editor.locator(".route-step").last().getByText("跳过").click();
  await expect(editor.getByRole("status")).toContainText("重新选择");
  await editor.getByText("保存路线", { exact: true }).click();
  await expect(card).toContainText("尚未选择续学点");
  await expect(card).toContainText("算到内积");
  await expect(dock.locator(".inquiry-row")).toHaveCount(1);
});

test("manual route cancellation and stale-window recovery preserve both edits", async ({ page }) => {
  const dock = page.locator(".sandbox-dock");
  const tab = dock.getByRole("button", { name: "我的问题" });
  await tab.click();
  const input = dock.locator(".inquiry-inline-text");
  await input.fill("向量分解");
  await input.press("Enter");
  await tab.click();
  await dock.locator(".inquiry-row-more").click();
  await dock.getByText("新建路线").click();
  const editor = dock.locator(".route-editor");
  await editor.getByLabel("这一步要做什么？").fill("画图");
  await editor.getByText("取消", { exact: true }).click();
  await expect(dock.locator(".route-saved")).toHaveCount(0);
  await dock.getByText("新建路线").click();
  await editor.getByLabel("这一步要做什么？").fill("分解向量");
  await editor.getByText("保存路线", { exact: true }).click();
  const card = dock.locator(".route-saved");
  await expect(card).toContainText("分解向量");
  await card.getByRole("button", { name: "编辑路线" }).click();
  await editor.getByLabel("上次尝试").fill("本地推导");
  await page.evaluate(() => window.appHarness.advanceRouteRevision());
  await editor.getByRole("button", { name: "保存路线" }).click();
  await expect(editor.getByRole("status")).toContainText("已有新版本");
  await expect(editor.getByLabel("上次尝试")).toHaveValue("本地推导");
  await editor.getByRole("button", { name: "另存为新路线" }).click();
  await expect(card).toHaveCount(2);
  await expect(card.first()).toContainText("另一窗口的目标");
  await expect(card.last()).toContainText("本地推导");
});
