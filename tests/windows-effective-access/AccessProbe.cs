using System;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Runtime.Versioning;
using System.Security;
using System.Security.Principal;
using Microsoft.Win32.SafeHandles;

[SupportedOSPlatform("windows")]
public static class AccessProbe
{
  private const uint ShareAll = 7;
  private const uint OpenExisting = 3;
  private const uint BackupSemantics = 0x02000000;
  private const uint Read = 0x80000000;
  private const uint Write = 0x40000000;
  private const uint Delete = 0x00010000;
  private const uint WriteDac = 0x00040000;
  private const uint ListDirectory = 1;
  private const uint AddFile = 2;
  private const uint DeleteChild = 0x40;
  private const uint DuplicateSameAccess = 2;
  private const int AccessDenied = 5;

  [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  private static extern bool LogonUser(
    string user, string domain, IntPtr password, int logonType, int provider,
    out SafeAccessTokenHandle token);

  [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  private static extern SafeFileHandle CreateFile(
    string path, uint access, uint share, IntPtr security, uint creation,
    uint flags, IntPtr template);

  [DllImport("kernel32.dll")]
  private static extern IntPtr GetCurrentProcess();

  [DllImport("kernel32.dll", SetLastError = true)]
  private static extern bool DuplicateHandle(
    IntPtr sourceProcess, IntPtr source, IntPtr targetProcess, out IntPtr target,
    uint access, bool inherit, uint options);

  public static void Run(
    string username, SecureString password, string expectedSid, string directory,
    string[] files, string controlDirectory, string controlFile)
  {
    using (SafeAccessTokenHandle token = LogOn(username, password))
    {
      WindowsIdentity.RunImpersonated(token, () =>
      {
        AssertIdentity(expectedSid);
        CheckDirectory(controlDirectory, true);
        CheckFile(controlFile, true);
        string home = Directory.GetParent(directory).FullName;
        string root = Directory.GetParent(home).FullName;
        CheckParent(home);
        CheckParent(root);
        CheckDirectory(directory, false);
        foreach (string file in files)
          CheckFile(file, false);
      });
    }
  }

  public static long DuplicateTokenForProcess(
    string username, SecureString password, string expectedSid, Process process)
  {
    using (SafeAccessTokenHandle token = LogOn(username, password))
    {
      WindowsIdentity.RunImpersonated(token, () => AssertIdentity(expectedSid));
      if (!DuplicateHandle(
        GetCurrentProcess(), token.DangerousGetHandle(), process.Handle,
        out IntPtr duplicated, 0, false, DuplicateSameAccess))
        throw new Win32Exception(Marshal.GetLastWin32Error(), "Cannot duplicate the test token");
      return duplicated.ToInt64();
    }
  }

  private static SafeAccessTokenHandle LogOn(string username, SecureString password)
  {
    IntPtr passwordPointer = Marshal.SecureStringToGlobalAllocUnicode(password);
    try
    {
      if (!LogonUser(username, ".", passwordPointer, 3, 0, out SafeAccessTokenHandle token))
        throw new Win32Exception(Marshal.GetLastWin32Error(), "Cannot log on the test user");
      return token;
    }
    finally
    {
      Marshal.ZeroFreeGlobalAllocUnicode(passwordPointer);
    }
  }

  private static void AssertIdentity(string expectedSid)
  {
    using (WindowsIdentity identity = WindowsIdentity.GetCurrent())
    {
      if (identity.User == null || identity.User.Value != expectedSid)
        throw new InvalidOperationException("The impersonated user SID does not match");
      if (new WindowsPrincipal(identity).IsInRole(WindowsBuiltInRole.Administrator))
        throw new InvalidOperationException("The test user must not be an administrator");
    }
  }

  private static void CheckParent(string path)
  {
    Check(path, ListDirectory, true, true, "list parent directory");
    Check(path, AddFile, true, false, "create a file in parent");
    Check(path, DeleteChild, true, false, "delete a child from parent");
    Check(path, WriteDac, true, false, "change parent DACL");
  }

  private static void CheckDirectory(string path, bool allowed)
  {
    Check(path, ListDirectory, true, allowed, "list directory");
    Check(path, AddFile, true, allowed, "create a file");
    Check(path, DeleteChild, true, allowed, "delete a child");
    Check(path, Delete, true, allowed, "delete directory");
    Check(path, WriteDac, true, allowed, "change directory DACL");
  }

  private static void CheckFile(string path, bool allowed)
  {
    Check(path, Read, false, allowed, "read");
    Check(path, Write, false, allowed, "write");
    Check(path, Delete, false, allowed, "delete");
    Check(path, WriteDac, false, allowed, "change DACL");
  }

  private static void Check(string path, uint access, bool directory, bool allowed, string action)
  {
    using (SafeFileHandle handle = CreateFile(
      path, access, ShareAll, IntPtr.Zero, OpenExisting,
      directory ? BackupSemantics : 0, IntPtr.Zero))
    {
      if (handle.IsInvalid)
      {
        int error = Marshal.GetLastWin32Error();
        if (allowed || error != AccessDenied)
          throw new Win32Exception(error, "Unexpected failure to " + action + " on " + path);
        Console.WriteLine("Denied " + action + ": " + path);
      }
      else if (!allowed)
      {
        throw new InvalidOperationException("Unexpected permission to " + action + " on " + path);
      }
      else
      {
        Console.WriteLine("Allowed " + action + " on positive control: " + path);
      }
    }
  }
}
