using System.Reflection;
using System.Text.Json;
using TypeClipboard;

internal static class Regression
{
    private static void Check(bool condition, string name)
    {
        if (!condition) throw new Exception(name);
        Console.WriteLine($"PASS {name}");
    }

    [STAThread]
    private static void Main()
    {
        Application.Idle += RunOnce;
        Application.Run();
    }

    private static async void RunOnce(object? sender, EventArgs args)
    {
        Application.Idle -= RunOnce;
        SynchronizationContext.SetSynchronizationContext(new WindowsFormsSynchronizationContext());
        string directory = Path.Combine(Path.GetTempPath(), "TypeClipboard-tests-" + Guid.NewGuid());
        Directory.CreateDirectory(directory);
        try
        {
            TypeHistoryStore store = new(Path.Combine(directory, "history.json"));
            for (int i = 0; i < 20; i++) store.AddOrReuse($"pinned-{i}", 20).IsPinned = true;
            for (int i = 0; i < 25; i++) store.AddOrReuse($"normal-{i}", 20);
            Check(store.Items.Count == 40 && store.Items.Count(x => x.IsPinned) == 20 &&
                store.Items.Any(x => x.Content == "normal-24"), "Pinned entries preserve unpinned capacity");

            store.Items.Clear();
            TypeHistoryItem item = store.AddOrReuse(new string('x', 2_000_000), 20);
            Task saving = store.SaveAsync();
            item.Status = TypeHistoryStatus.Failed;
            store.Items.Clear();
            await saving;
            TypeHistoryStore loaded = new(Path.Combine(directory, "history.json"));
            await loaded.LoadAsync();
            Check(loaded.Items.Count == 1 && loaded.Items[0].Status == TypeHistoryStatus.Started,
                "Save owns a stable collection and field snapshot");
            await Task.WhenAll(store.SaveAsync(), store.SaveAsync());
            await loaded.LoadAsync();
            Check(loaded.Items.Count == 0, "Queued saves persist latest deletion");

            string preview = item.Preview;
            Check(preview.Length <= 301 && ReferenceEquals(preview, item.Preview), "Long preview is bounded and cached");
            item.Content = "one\r\ntwo\rthree\nfour";
            Check(item.Preview == string.Join(Environment.NewLine, "one", "two", "three") + "…",
                "Preview invalidates and handles mixed newlines");
            Check(!JsonSerializer.Serialize(item).Contains("Preview"), "Preview stays out of persisted data");
            item.Content = new string('a', 299) + char.ConvertFromUtf32(0x1F600);
            Check(item.Preview == new string('a', 299) + "…", "Preview preserves surrogate pair boundary");
            Check(!new AppSettings().SaveTypeHistory &&
                JsonSerializer.Deserialize<AppSettings>("{\"SaveTypeHistory\":true}")!.SaveTypeHistory,
                "History defaults off and preserves explicit opt-in");

            using MainForm form = new();
            _ = form.Handle;
            MethodInfo startTyping = typeof(MainForm).GetMethod("StartTypingAsync", BindingFlags.Instance | BindingFlags.NonPublic)!;
            await (Task)startTyping.Invoke(form, ["during load", IntPtr.Zero, Keys.None, IntPtr.Zero])!;
            FieldInfo historyField = typeof(MainForm).GetField("_historyStore", BindingFlags.Instance | BindingFlags.NonPublic)!;
            Check(!form.Enabled && ((TypeHistoryStore)historyField.GetValue(form)!).Items.Count == 0,
                "Initialization blocks input and history changes");
            FieldInfo initializing = typeof(MainForm).GetField("_isInitializing", BindingFlags.Instance | BindingFlags.NonPublic)!;
            MethodInfo togglePin = typeof(MainForm).GetMethod("ToggleHistoryPinAsync", BindingFlags.Instance | BindingFlags.NonPublic)!;
            TypeHistoryStore pinStore = new(Path.Combine(directory, "pins.json"));
            for (int i = 0; i < 20; i++) pinStore.AddOrReuse($"pin-test-{i}", 20);
            TypeHistoryItem unpin = pinStore.Items[0];
            unpin.IsPinned = true;
            pinStore.AddOrReuse("newest", 20);
            historyField.SetValue(form, pinStore);
            await (Task)togglePin.Invoke(form, [unpin])!;
            Check(unpin.IsPinned, "Initialization blocks pin mutations");
            initializing.SetValue(form, false);
            ((AppSettings)typeof(MainForm).GetField("_settings", BindingFlags.Instance | BindingFlags.NonPublic)!.GetValue(form)!).MaximumHistoryItems = 20;
            await (Task)togglePin.Invoke(form, [unpin])!;
            TypeHistoryStore pinReload = new(Path.Combine(directory, "pins.json"));
            await pinReload.LoadAsync();
            Check(pinReload.Items.Count(x => !x.IsPinned) == 20, "Unpin trims and persists capacity immediately");
            TaskCompletionSource pending = new();
            FieldInfo typingTask = typeof(MainForm).GetField("_typingTask", BindingFlags.Instance | BindingFlags.NonPublic)!;
            typingTask.SetValue(form, pending.Task);
            MethodInfo closing = typeof(MainForm).GetMethod("MainForm_FormClosing", BindingFlags.Instance | BindingFlags.NonPublic)!;
            FormClosingEventArgs closeArgs = new(CloseReason.UserClosing, false);
            closing.Invoke(form, [form, closeArgs]);
            Check(closeArgs.Cancel && !form.IsDisposed, "Close waits for active work");
            pending.SetResult();
            for (int i = 0; i < 100 && !form.IsDisposed; i++) await Task.Delay(10);
            Check(form.IsDisposed, "Close completes after active work finishes");

            using MainForm failingForm = new();
            _ = failingForm.Handle;
            string blockedPath = Path.Combine(directory, "blocked.json");
            Directory.CreateDirectory(blockedPath);
            typeof(MainForm).GetField("_historyStore", BindingFlags.Instance | BindingFlags.NonPublic)!
                .SetValue(failingForm, new TypeHistoryStore(blockedPath));
            MethodInfo save = typeof(MainForm).GetMethod("SaveHistoryAsync", BindingFlags.Instance | BindingFlags.NonPublic)!;
            await (Task)save.Invoke(failingForm, ["saved"])!;
            closing.Invoke(failingForm, [failingForm, new FormClosingEventArgs(CloseReason.UserClosing, false)]);
            for (int i = 0; i < 100 && !failingForm.Enabled; i++) await Task.Delay(10);
            Check(!failingForm.IsDisposed && failingForm.Enabled, "Save failure keeps close recoverable");
            Directory.Delete(blockedPath);
            closing.Invoke(failingForm, [failingForm, new FormClosingEventArgs(CloseReason.UserClosing, false)]);
            for (int i = 0; i < 100 && !failingForm.IsDisposed; i++) await Task.Delay(10);
            Check(failingForm.IsDisposed && File.Exists(blockedPath), "Close retries persistence after storage recovery");

            string settingsPath = Path.Combine(directory, "settings.json");
            File.WriteAllText(settingsPath, "{\"SaveTypeHistory\":true}");
            bool failSettings = true;
            using MainForm settingsForm = new(settings =>
            {
                if (failSettings) throw new IOException("Simulated settings write failure");
                File.WriteAllText(settingsPath, JsonSerializer.Serialize(settings));
            });
            _ = settingsForm.Handle;
            initializing.SetValue(settingsForm, false);
            typeof(MainForm).GetMethod("SetHistorySaving", BindingFlags.Instance | BindingFlags.NonPublic)!
                .Invoke(settingsForm, [false]);
            AppSettings sessionSettings = (AppSettings)typeof(MainForm).GetField("_settings", BindingFlags.Instance | BindingFlags.NonPublic)!.GetValue(settingsForm)!;
            Check(!sessionSettings.SaveTypeHistory && JsonSerializer.Deserialize<AppSettings>(File.ReadAllText(settingsPath))!.SaveTypeHistory,
                "Failed privacy save keeps history disabled for this session");
            closing.Invoke(settingsForm, [settingsForm, new FormClosingEventArgs(CloseReason.UserClosing, false)]);
            Check(!settingsForm.IsDisposed && settingsForm.Enabled, "Failed settings persistence postpones exit");
            failSettings = false;
            closing.Invoke(settingsForm, [settingsForm, new FormClosingEventArgs(CloseReason.UserClosing, false)]);
            for (int i = 0; i < 100 && !settingsForm.IsDisposed; i++) await Task.Delay(10);
            Check(settingsForm.IsDisposed && !JsonSerializer.Deserialize<AppSettings>(File.ReadAllText(settingsPath))!.SaveTypeHistory,
                "Exit retries and persists privacy choice for restart");
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine(ex);
            Environment.ExitCode = 1;
        }
        finally
        {
            Directory.Delete(directory, recursive: true);
            Application.ExitThread();
        }
    }
}
