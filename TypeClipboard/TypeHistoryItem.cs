namespace TypeClipboard;

internal enum TypeHistoryStatus
{
    Started,
    Completed,
    Stopped,
    Failed
}

internal sealed class TypeHistoryItem
{
    public Guid Id { get; set; } = Guid.NewGuid();
    private string _content = string.Empty;
    private string? _preview;
    public string Content
    {
        get => _content;
        set { _content = value; _preview = null; }
    }
    [System.Text.Json.Serialization.JsonIgnore]
    public string Preview => _preview ??= BuildPreview(_content);

    private static string BuildPreview(string content)
    {
        const int maximumCharacters = 300;
        int length = Math.Min(content.Length, maximumCharacters);
        if (length < content.Length && char.IsHighSurrogate(content[length - 1]) &&
            char.IsLowSurrogate(content[length])) length--;
        string prefix = content[..length];
        string[] lines = prefix.Replace("\r\n", "\n").Replace('\r', '\n').Split('\n');
        string preview = string.Join(Environment.NewLine, lines.Take(3));
        return content.Length > maximumCharacters || lines.Length > 3 ? preview + "…" : preview;
    }
    public DateTimeOffset CreatedAt { get; set; }
    public DateTimeOffset LastUsedAt { get; set; }
    public int UseCount { get; set; } = 1;
    public TypeHistoryStatus Status { get; set; }
    public bool IsPinned { get; set; }
}
