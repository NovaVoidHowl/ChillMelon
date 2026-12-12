using System;

namespace MelonLoader
{
  [AttributeUsage(AttributeTargets.Assembly, AllowMultiple = true)]
  public class MelonInfoAttribute : Attribute
  {
    public MelonInfoAttribute(Type type, string name, string version, string author, string link = null) { }
  }
}
