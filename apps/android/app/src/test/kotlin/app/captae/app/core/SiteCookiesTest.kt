package app.captae.app.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** WebView 给的一条 cookie 的文字怎么读（[SiteCookies.parse]）。读错域名或过期时间，yt-dlp 就当没登录。 */
class SiteCookiesTest {
  @Test fun `整个网站都能用的`() {
    val c = SiteCookies.parse("SESSDATA=ab%2Cc=; domain=.bilibili.com; path=/; expires=Sat, 01 Jan 2028 00:00:00 GMT; secure; httponly; samesite=none", "www.bilibili.com")!!
    assertEquals("SESSDATA", c.name)
    // 值里的等号留着
    assertEquals("ab%2Cc=", c.value)
    assertEquals(".bilibili.com", c.domain)
    assertEquals(1_830_297_600L, c.expires)
    assertTrue(c.secure)
    assertTrue(c.httpOnly)
  }

  @Test fun `只有名字和值的用给的域名，关掉就没的没有过期时间`() {
    val c = SiteCookies.parse(" a=1", ".douyin.com")!!
    assertEquals(".douyin.com", c.domain)
    assertEquals("/", c.path)
    assertNull(c.expires)
    assertFalse(c.secure)
    assertFalse(c.httpOnly)
  }

  @Test fun `不成样子的不要`() {
    assertNull(SiteCookies.parse("", "x.com"))
    assertNull(SiteCookies.parse("=1; path=/", "x.com"))
    assertNull(SiteCookies.parse("novalue; path=/", "x.com"))
  }

  @Test fun `只在某个目录下用的，网址和要删的路径`() {
    assertEquals("www.a.com" to "/members/v/1", SiteCookies.place("https://WWW.a.com/members/v/1?x=1#y"))
    assertEquals("a.com" to "/", SiteCookies.place("https://a.com"))
    assertNull(SiteCookies.place("about:blank"))
    assertTrue(SiteCookies.under("https://v.a.com/members", "a.com"))
    assertFalse(SiteCookies.under("https://ba.com/members", "a.com"))
    assertEquals(listOf("/", "/a", "/a/", "/a/b"), SiteCookies.parents("/a/b"))
    assertEquals(listOf("/", "/a", "/a/"), SiteCookies.parents("/a/"))
    assertEquals(listOf("/"), SiteCookies.parents("/"))
    assertEquals(setOf("a", "b"), SiteCookies.names("a=1; b=x=y"))
  }
}
