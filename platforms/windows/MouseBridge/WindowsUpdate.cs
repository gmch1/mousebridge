// SPDX-License-Identifier: GPL-3.0-or-later

using System.IO.Compression;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using Org.BouncyCastle.Math.EC.Rfc8032;

namespace MouseBridge.Windows;

internal sealed record WindowsUpdate(string Version, string Sha256, string Signature)
{
    internal const string PublicKey = "p5C1GSj0p2P2eVmKlMIc4yJrNOIjdf3+dqgrMowLfm0=";
    private const string Downloads = "https://github.com/gmch1/mousebridge-releases/releases/download";
    // Keep the smaller original channel compatible with 0.1.1 clients.
#if PORTABLE
    internal const string Flavor = "-portable";
    internal const int MaxPackageBytes = 128 * 1024 * 1024;
#else
    internal const string Flavor = "";
    internal const int MaxPackageBytes = 32 * 1024 * 1024;
#endif
    internal const string Feed = Downloads + "/windows-appcast/windows" + Flavor + ".json";
    internal string PackageName => $"MouseBridge-v{Version}{Flavor}-win-x64";
    internal static readonly System.Version Current = typeof(WindowsUpdate).Assembly.GetName().Version!;
    internal static string DisplayVersion => Current.ToString(3) + "-preview";

    internal byte[] SignedBytes() => Encoding.ASCII.GetBytes($"MouseBridge/win-x64{Flavor}/v1\n{Version}\n{Sha256}\n");

    internal static WindowsUpdate Parse(byte[] json, string publicKey = PublicKey)
    {
        WindowsUpdate update = JsonSerializer.Deserialize<WindowsUpdate>(json)
            ?? throw new InvalidDataException("Missing Windows update.");
        if (!System.Version.TryParse(update.Version, out var version) || version.Build < 0 ||
            version.ToString(3) != update.Version || update.Sha256 is not { Length: 64 } ||
            !update.Sha256.All(char.IsAsciiHexDigit) || update.Signature is not { Length: 88 })
            throw new InvalidDataException("Invalid Windows update metadata.");

        byte[] signature = Convert.FromBase64String(update.Signature);
        byte[] message = update.SignedBytes();
        if (signature.Length != Ed25519.SignatureSize ||
            !Ed25519.Verify(signature, 0, Convert.FromBase64String(publicKey), 0, message, 0, message.Length))
            throw new InvalidDataException("Windows update signature verification failed.");
        return update;
    }

    internal bool IsNewer => new System.Version(Version) > Current;
    internal string Url => $"{Downloads}/windows-v{Version}/{PackageName}.zip";

    internal void Verify(byte[] archive)
    {
        if (archive.Length > MaxPackageBytes ||
            !SHA256.HashData(archive).AsSpan().SequenceEqual(Convert.FromHexString(Sha256)))
            throw new InvalidDataException("Windows update checksum mismatch.");
    }

    internal void ExtractProgram(byte[] archive, string destination)
    {
        Verify(archive);
        using ZipArchive zip = new(new MemoryStream(archive), ZipArchiveMode.Read);
        // Only the signed, single-file application is installed. No archive path
        // is ever resolved against the installed directory.
        string name = $"{PackageName}/MouseBridge.exe";
        var app = zip.Entries.Single(e => e.FullName.Replace('\\', '/') == name);
        if (app.Length is <= 0 or > 2L * MaxPackageBytes)
            throw new InvalidDataException("Unexpected executable size.");
        app.ExtractToFile(destination);
    }
}
