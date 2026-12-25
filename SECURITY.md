# Security

Please report security problems in private. Do not open a public issue for them.

Use [a private report on GitHub](https://github.com/BatchRouter/StoreWiz/security/advisories/new), or write to hello@batchrouter.com with "StoreWiz security" as the subject.

Say what you did, what happened and which version you used. For a listed program that does harm, name the entry and the file's SHA-256.

## What StoreWiz protects

* It reads libraries and downloads only over https.
* It checks every download's size and SHA-256 before ExeWiz sees it.
* It checks that the package has the listed id and version before installing.
* It installs only after you choose to.
* It takes updates only from the library an app came from, and asks before it changes that library.

## What it does not protect

A library's keeper decides what the entries say, so a bad library can offer a bad program with a matching hash. A listing is not a promise that a program is safe. Installed programs run with your own rights.

StoreWiz checks the size and SHA-256 of a download itself and does not mark the file as coming from the internet. Windows SmartScreen and macOS Gatekeeper therefore do not check the apps it installs.
