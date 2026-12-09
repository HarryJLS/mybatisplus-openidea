package demo;

public interface UserMapper {
    User findById(long id);
    int deleteById(long id);
}
