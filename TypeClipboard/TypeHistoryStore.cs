using System.Text.Json;
using System.Text.Json.Serialization;

namespace TypeClipboard;

internal sealed class TypeHistoryStore
{
    private readonly string _path;

    public TypeHistoryStore(string? path = null)
    {
        _path = path ?? Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
            "TypeClipboard", "type-history.json");
    }

    private readonly SemaphoreSlim _saveLock = new(1, 1);
    private readonly JsonSerializerOptions _jsonOptions = new()
    {
        WriteIndented = true,
        Converters = { new JsonStringEnumConverter() }
    };

    public List<TypeHistoryItem> Items { get; private set; } = [];

    public async Task LoadAsync()
    {
        string path = _path;
        if (!File.Exists(path) || new FileInfo(path).Length == 0)
        {
            return;
        }

        try
        {
            await using FileStream stream = File.OpenRead(path);
            List<TypeHistoryItem?>? loadedItems =
                await JsonSerializer.DeserializeAsync<List<TypeHistoryItem?>>(stream, _jsonOptions);
            if (!IsValid(loadedItems))
            {
                throw new JsonException("Type History contains invalid records.");
            }

            Items = loadedItems!.Select(item => item!).ToList();
        }
        catch (JsonException)
        {
            string directory = Path.GetDirectoryName(path)!;
            string corruptedPath = Path.Combine(directory, $"type-history-corrupted-{DateTime.Now:yyyyMMdd-HHmmssfff}.json");
            File.Move(path, corruptedPath, overwrite: true);
            Items = [];
        }
    }

    public TypeHistoryItem AddOrReuse(string content, int maximumItems)
    {
        maximumItems = Math.Clamp(maximumItems, 20, 1000);
        DateTimeOffset now = DateTimeOffset.Now;
        TypeHistoryItem? item = Items.FirstOrDefault(candidate => candidate.Content == content);
        if (item is null)
        {
            item = new TypeHistoryItem
            {
                Content = content,
                CreatedAt = now,
                LastUsedAt = now,
                Status = TypeHistoryStatus.Started
            };
            Items.Add(item);
        }
        else
        {
            item.LastUsedAt = now;
            item.UseCount++;
            item.Status = TypeHistoryStatus.Started;
        }

        Trim(maximumItems);
        return item;
    }

    public void Trim(int maximumItems)
    {
        maximumItems = Math.Clamp(maximumItems, 20, 1000);
        TypeHistoryItem[] unpinned = Items.Where(item => !item.IsPinned)
            .OrderBy(item => item.LastUsedAt).ToArray();
        foreach (TypeHistoryItem item in unpinned.Take(Math.Max(0, unpinned.Length - maximumItems)))
            Items.Remove(item);
    }

    public async Task SaveAsync()
    {
        await _saveLock.WaitAsync();
        try
        {
            // Called on the UI thread: capture values before the first file I/O await.
            TypeHistoryItem[] snapshot = Items.Select(item => new TypeHistoryItem
            {
                Id = item.Id, Content = item.Content, CreatedAt = item.CreatedAt,
                LastUsedAt = item.LastUsedAt, UseCount = item.UseCount,
                Status = item.Status, IsPinned = item.IsPinned
            }).ToArray();
            string path = _path;
            Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            string temporaryPath = path + ".tmp";
            await using (FileStream stream = new(temporaryPath, FileMode.Create, FileAccess.Write, FileShare.None))
            {
                await JsonSerializer.SerializeAsync(stream, snapshot, _jsonOptions);
                await stream.FlushAsync();
            }
            File.Move(temporaryPath, path, overwrite: true);
        }
        finally
        {
            _saveLock.Release();
        }
    }

    private static bool IsValid(List<TypeHistoryItem?>? items)
    {
        if (items is null) return false;

        HashSet<Guid> ids = [];
        foreach (TypeHistoryItem? item in items)
        {
            if (item is null ||
                item.Id == Guid.Empty ||
                item.Content is null ||
                string.IsNullOrWhiteSpace(item.Content) ||
                item.CreatedAt == default ||
                item.LastUsedAt == default ||
                item.UseCount < 1 ||
                !Enum.IsDefined(item.Status) ||
                !ids.Add(item.Id))
            {
                return false;
            }
        }

        return true;
    }
}
